//! Artwork: fetched off-thread, bounded in memory and on disk, blurhash while loading.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime};

use eframe::egui::{
    Color32, ColorImage, CornerRadius, Painter, Rect, Shape, TextureHandle, TextureOptions,
    epaint::RectShape, pos2, vec2,
};
use gstream_api::{Client, models::ImageRef};
use tokio::sync::Semaphore;

use crate::task::Rt;
use crate::theme;

/// A phone shares its memory with everything else and shows less at once.
const PHONE: bool = cfg!(not(windows));
const MEMORY_BUDGET: usize = if PHONE { 96 << 20 } else { 160 << 20 };
/// What stays when artwork has not been on screen for a while.
const MEMORY_REST: usize = if PHONE { 32 << 20 } else { 48 << 20 };
const STALE: f64 = 30.0;
/// Bytes of pictures handed to the graphics chip per frame on a phone, where more makes it late.
/// At least one goes in every frame.
const UPLOAD: usize = if PHONE { 2 << 20 } else { usize::MAX };
/// Pictures turned into pixels at the same time: each takes a core from the interface.
const DECODERS: usize = if PHONE { 2 } else { 8 };
/// The widths that are asked for. A phone's sizes in between keep its textures small.
const WIDTHS: &[u32] = if PHONE {
    &[
        120, 240, 360, 420, 480, 540, 640, 800, 960, 1080, 1280, 1920,
    ]
} else {
    &[120, 240, 360, 540, 800, 1280, 1920]
};

/// The size to ask for to fill this many pixels.
fn width_for(pixels: f32) -> u32 {
    let want = pixels as u32;
    let fits = WIDTHS.iter().copied().find(|w| *w + 20 >= want);
    fits.unwrap_or(1920)
}

/// Where a cover comes from: the server, or a public database.
#[derive(Clone, PartialEq)]
pub enum Picture {
    Server(ImageRef),
    Web(String),
}

enum Slot {
    Loading,
    Ready { tex: TextureHandle, since: f64 },
    Failed { at: f64 },
}

struct Entry {
    slot: Slot,
    used: f64,
}

type Loaded = (String, Option<ColorImage>);

pub struct Images {
    rt: Rt,
    entries: HashMap<String, Entry>,
    blurs: HashMap<String, Option<TextureHandle>>,
    limit: Arc<Semaphore>,
    decoding: Arc<Semaphore>,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    /// Decoded and waiting for a frame with room for them.
    waiting: VecDeque<Loaded>,
    dir: PathBuf,
    /// Allowed space on disk in MB; nothing is written at 0.
    disk: u32,
    now: f64,
}

impl Images {
    pub fn new(rt: Rt, disk: u32) -> Self {
        let (tx, rx) = channel();
        let dir = crate::config::cache_dir();
        let _ = std::fs::create_dir_all(&dir);
        let prune = dir.clone();
        std::thread::spawn(move || prune_disk(&prune, u64::from(disk) << 20));
        Self {
            rt,
            entries: HashMap::new(),
            blurs: HashMap::new(),
            limit: Arc::new(Semaphore::new(8)),
            decoding: Arc::new(Semaphore::new(DECODERS)),
            tx,
            rx,
            waiting: VecDeque::new(),
            dir,
            disk,
            now: 0.0,
        }
    }

    /// Once per frame: takes in finished images and evicts unused ones.
    pub fn begin_frame(&mut self, now: f64) {
        self.now = now;
        let mut added = false;
        self.waiting.extend(self.rx.try_iter());
        let mut uploaded = 0;
        let bytes = |image: &Option<ColorImage>| image.as_ref().map_or(0, |i| i.pixels().len() * 4);
        while let Some((_, next)) = self.waiting.front()
            && (uploaded == 0 || bytes(next) <= UPLOAD.saturating_sub(uploaded))
            && let Some((key, image)) = self.waiting.pop_front()
        {
            uploaded += bytes(&image);
            let slot = match image {
                Some(image) => {
                    let options = TextureOptions::LINEAR;
                    let tex = self.rt.ctx.load_texture("artwork", image, options);
                    Slot::Ready { tex, since: now }
                }
                None => Slot::Failed { at: now },
            };
            self.entries.insert(key, Entry { slot, used: now });
            added = true;
        }
        if !self.waiting.is_empty() {
            self.rt.ctx.request_repaint();
        }
        if added {
            self.evict();
        }
    }

    /// Releases artwork that hasn't been shown for a while. Returns when to look again.
    pub fn trim(&mut self, now: f64) -> Option<f64> {
        self.now = now;
        let total = self.shrink(MEMORY_REST, STALE);
        (total > MEMORY_REST).then_some(STALE)
    }

    /// Releases everything, for a window nobody sees.
    pub fn release(&mut self) {
        // Asked again when they are wanted again.
        for (key, _) in self.waiting.drain(..) {
            self.entries.remove(&key);
        }
        self.entries
            .retain(|_, e| matches!(e.slot, Slot::Loading | Slot::Failed { .. }));
        self.blurs.clear();
    }

    /// Failed ones get another chance, after the connection has changed.
    pub fn retry(&mut self) {
        self.entries
            .retain(|_, e| !matches!(e.slot, Slot::Failed { .. }));
    }

    fn evict(&mut self) {
        self.shrink(MEMORY_BUDGET, 2.0);
        if self.blurs.len() > 400 {
            self.blurs.clear();
        }
    }

    /// Drops the longest unused textures until `budget` fits, sparing recently used ones.
    fn shrink(&mut self, budget: usize, unused_for: f64) -> usize {
        let size = |e: &Entry| {
            if let Slot::Ready { tex, .. } = &e.slot {
                tex.byte_size()
            } else {
                0
            }
        };
        let mut total: usize = self.entries.values().map(size).sum();
        if total <= budget {
            return total;
        }
        let mut old: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, e)| e.used < self.now - unused_for)
            .map(|(k, e)| (e.used, k.clone()))
            .collect();
        old.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, key) in old {
            if total <= budget * 3 / 4 {
                break;
            }
            if let Some(e) = self.entries.remove(&key) {
                total -= size(&e);
            }
        }
        total
    }

    pub fn set_limit(&mut self, megabytes: u32) {
        self.disk = megabytes;
        prune_disk(&self.dir, u64::from(megabytes) << 20);
    }

    pub fn clear_disk(&self) {
        prune_disk(&self.dir, 0);
    }

    /// The texture for a server path, requesting it if needed. `None` while loading.
    pub fn get(&mut self, client: &Client, path: String) -> Option<(TextureHandle, f64)> {
        let key = format!("{}{path}", client.base());
        let client = client.clone();
        self.load(key, async move { client.bytes(&path).await })
    }

    /// The same for a cover from a public database.
    fn get_url(&mut self, url: &str) -> Option<(TextureHandle, f64)> {
        let asked = url.to_owned();
        self.load(url.to_owned(), async move {
            gstream_api::discover::picture(&asked).await
        })
    }

    fn load(
        &mut self,
        key: String,
        fetch: impl Future<Output = gstream_api::Result<Vec<u8>>> + Send + 'static,
    ) -> Option<(TextureHandle, f64)> {
        if let Some(e) = self.entries.get_mut(&key) {
            e.used = self.now;
            match &e.slot {
                Slot::Ready { tex, since } => return Some((tex.clone(), *since)),
                Slot::Failed { at } if self.now - at > 30.0 => {}
                _ => return None,
            }
        }
        self.entries.insert(
            key.clone(),
            Entry {
                slot: Slot::Loading,
                used: self.now,
            },
        );
        let (limit, tx, ctx) = (self.limit.clone(), self.tx.clone(), self.rt.ctx.clone());
        let decoding = self.decoding.clone();
        let file = self.dir.join(cache_name(&key));
        let keep = self.disk > 0;
        self.rt.spawn(async move {
            let _permit = limit.acquire().await;
            let from_disk = {
                let _turn = decoding.acquire().await;
                let file = file.clone();
                tokio::task::spawn_blocking(move || decode(&std::fs::read(file).ok()?))
                    .await
                    .ok()
                    .flatten()
            };
            let image = match from_disk {
                Some(i) => Some(i),
                None => match fetch.await {
                    Ok(bytes) => {
                        let _turn = decoding.acquire().await;
                        tokio::task::spawn_blocking(move || {
                            let image = decode(&bytes)?;
                            if keep {
                                let _ = std::fs::write(file, &bytes);
                            }
                            Some(image)
                        })
                        .await
                        .ok()
                        .flatten()
                    }
                    Err(_) => None,
                },
            };
            let _ = tx.send((key, image));
            ctx.request_repaint();
        });
        None
    }

    fn blur(&mut self, hash: &str) -> Option<TextureHandle> {
        if !self.blurs.contains_key(hash) {
            let tex = blurhash(hash, 20, 20)
                .map(|i| self.rt.ctx.load_texture("blur", i, TextureOptions::LINEAR));
            self.blurs.insert(hash.to_owned(), tex);
        }
        self.blurs.get(hash)?.clone()
    }

    /// A soft breathing over a cover that is still on its way. Only for what is in view, at a
    /// pace that costs next to nothing, and not at all with reduced motion.
    fn pulse(&self, p: &Painter, rect: Rect, radius: CornerRadius, key: &str) {
        let waiting = matches!(
            self.entries.get(key),
            Some(Entry {
                slot: Slot::Loading,
                ..
            })
        );
        if !waiting || crate::ui::motion::still() || !p.clip_rect().intersects(rect) {
            return;
        }
        let k = ((self.now * 3.5).sin() * 0.5 + 0.5) as f32;
        p.rect_filled(rect, radius, theme::alpha(theme::text(), 0.02 + 0.07 * k));
        p.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }

    /// Paints artwork cropped to fill `rect`. Falls back to a quiet surface.
    pub fn paint(
        &mut self,
        p: &Painter,
        client: &Client,
        rect: Rect,
        image: Option<&ImageRef>,
        radius: f32,
    ) -> bool {
        let radius = CornerRadius::same(radius as u8);
        let Some(image) = image else {
            p.rect_filled(rect, radius, theme::raised());
            return false;
        };
        let width = width_for(rect.width() * p.pixels_per_point());
        let tex = self.get(client, image.path(width));
        let fade = tex.as_ref().map_or(0.0, |(_, since)| {
            ((self.now - since) / 0.3).clamp(0.0, 1.0) as f32
        });
        if fade < 1.0 {
            // A smaller size that a card already showed is better than a blur, and keeps the
            // picture the same while the large one is on its way.
            if let Some(t) = self.loaded(client, image, width) {
                p.add(textured(rect, radius, &t, cover(t.resolution(), rect), 1.0));
            } else if let Some(b) = image.blurhash.as_deref().and_then(|h| self.blur(h)) {
                let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                p.add(textured(rect, radius, &b, all, 1.0));
            } else {
                p.rect_filled(rect, radius, theme::raised());
            }
        }
        if tex.is_none() {
            let key = format!("{}{}", client.base(), image.path(width));
            self.pulse(p, rect, radius, &key);
        }
        if let Some((tex, _)) = &tex {
            p.add(textured(
                rect,
                radius,
                tex,
                cover(tex.resolution(), rect),
                fade,
            ));
            if fade < 1.0 {
                p.ctx().request_repaint();
            }
        }
        true
    }

    /// The largest size of a picture other than `width` that is already there. Asks for nothing.
    fn loaded(&mut self, client: &Client, image: &ImageRef, width: u32) -> Option<TextureHandle> {
        WIDTHS.iter().rev().filter(|w| **w != width).find_map(|w| {
            let key = format!("{}{}", client.base(), image.path(*w));
            let entry = self.entries.get_mut(&key)?;
            let Slot::Ready { tex, .. } = &entry.slot else {
                return None;
            };
            entry.used = self.now;
            Some(tex.clone())
        })
    }

    /// The texture of a cover that fills `pixels` across, once it is loaded. It shares the size
    /// with `paint` and `paint_url`, so that nothing is loaded twice.
    pub fn picture(
        &mut self,
        client: &Client,
        picture: &Picture,
        pixels: f32,
    ) -> Option<TextureHandle> {
        let found = match picture {
            Picture::Server(image) => self.get(client, image.path(width_for(pixels))),
            Picture::Web(url) => self.get_url(url),
        };
        found.map(|(texture, _)| texture)
    }

    /// A public cover cropped to fill `rect`. False while there is none to show.
    pub fn paint_url(&mut self, p: &Painter, rect: Rect, url: &str, radius: f32) -> bool {
        let radius = CornerRadius::same(radius as u8);
        let tex = if url.is_empty() {
            None
        } else {
            self.get_url(url)
        };
        let Some((tex, since)) = tex else {
            p.rect_filled(rect, radius, theme::raised());
            self.pulse(p, rect, radius, url);
            return false;
        };
        let fade = ((self.now - since) / 0.3).clamp(0.0, 1.0) as f32;
        if fade < 1.0 {
            p.rect_filled(rect, radius, theme::raised());
            p.ctx().request_repaint();
        }
        p.add(textured(
            rect,
            radius,
            &tex,
            cover(tex.resolution(), rect),
            fade,
        ));
        true
    }

    /// Paints artwork (e.g. a logo) scaled to fit, aligned left-bottom. Returns whether it is loaded.
    pub fn paint_fit(
        &mut self,
        p: &Painter,
        client: &Client,
        rect: Rect,
        image: &ImageRef,
    ) -> bool {
        let Some((tex, since)) = self.get(client, image.path(800)) else {
            return false;
        };
        let [w, h] = tex.resolution();
        let k = (rect.width() / w as f32).min(rect.height() / h as f32);
        let size = vec2(w as f32 * k, h as f32 * k);
        let r = Rect::from_min_size(pos2(rect.left(), rect.bottom() - size.y), size);
        let fade = ((self.now - since) / 0.3).clamp(0.0, 1.0) as f32;
        p.add(textured(
            r,
            CornerRadius::ZERO,
            &tex,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            fade,
        ));
        if fade < 1.0 {
            p.ctx().request_repaint();
        }
        true
    }
}

pub fn textured(
    rect: Rect,
    radius: CornerRadius,
    tex: &TextureHandle,
    uv: Rect,
    opacity: f32,
) -> Shape {
    RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(opacity))
        .with_texture(tex.id(), uv)
        .into()
}

/// UV rectangle that crops an image to the aspect ratio of `rect`.
pub fn cover([w, h]: [usize; 2], rect: Rect) -> Rect {
    let (img, dst) = (
        w as f32 / h.max(1) as f32,
        rect.width() / rect.height().max(1.0),
    );
    let (u, v) = if img > dst {
        (dst / img, 1.0)
    } else {
        (1.0, img / dst)
    };
    // Portrait crops favour the top, where faces and titles are.
    let top = if v < 1.0 { (1.0 - v) * 0.35 } else { 0.0 };
    Rect::from_min_size(pos2((1.0 - u) / 2.0, top), vec2(u, v))
}

pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let img = reader.decode().ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

fn cache_name(key: &str) -> String {
    // Two differently salted hashes; a collision would only show a wrong poster.
    let hash = |salt: u8| {
        let mut h = std::hash::DefaultHasher::new();
        (salt, key).hash(&mut h);
        h.finish()
    };
    format!("{:016x}{:016x}.img", hash(0), hash(1))
}

/// Removes the least recently written files beyond `budget`, and anything older than 60 days.
fn prune_disk(dir: &std::path::Path, budget: u64) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = read
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "img"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((
                m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                m.len(),
                e.path(),
            ))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut total = 0;
    for (time, len, path) in files {
        total += len;
        if total > budget
            || time
                .elapsed()
                .is_ok_and(|a| a > Duration::from_secs(60 * 86400))
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// <https://github.com/woltapp/blurhash/blob/master/Algorithm.md>
fn blurhash(hash: &str, w: usize, h: usize) -> Option<ColorImage> {
    const CHARS: &[u8] =
        b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~";
    let d: Vec<usize> = hash
        .bytes()
        .map(|b| CHARS.iter().position(|c| *c == b))
        .collect::<Option<_>>()?;
    let num = |r: std::ops::Range<usize>| d.get(r).map(|s| s.iter().fold(0, |a, b| a * 83 + b));
    let (nx, ny) = (num(0..1)? % 9 + 1, num(0..1)? / 9 + 1);
    if d.len() != 4 + 2 * nx * ny {
        return None;
    }
    let max = (num(1..2)? + 1) as f32 / 166.0;
    let linear = |v: usize| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let dc = num(2..6)?;
    let mut comps = vec![[
        linear(dc >> 16 & 255),
        linear(dc >> 8 & 255),
        linear(dc & 255),
    ]];
    for i in 1..nx * ny {
        let v = num(4 + i * 2..6 + i * 2)?;
        let ac = |q: usize| {
            let f = (q as f32 - 9.0) / 9.0;
            f.signum() * f * f * max
        };
        comps.push([ac(v / 361), ac(v / 19 % 19), ac(v % 19)]);
    }
    let cos = |i: usize, x: usize, n: usize| {
        (std::f32::consts::PI * i as f32 * x as f32 / n as f32).cos()
    };
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let mut c = [0.0f32; 3];
            for (i, comp) in comps.iter().enumerate() {
                let basis = cos(i % nx, x, w) * cos(i / nx, y, h);
                (0..3).for_each(|k| c[k] += comp[k] * basis);
            }
            let srgb = |v: f32| {
                let v = v.clamp(0.0, 1.0);
                ((if v <= 0.003_130_8 {
                    v * 12.92
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                }) * 255.0) as u8
            };
            px.push(Color32::from_rgb(srgb(c[0]), srgb(c[1]), srgb(c[2])));
        }
    }
    Some(ColorImage::new([w, h], px))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurhash_decodes_and_rejects_garbage() {
        let i = blurhash("LEHV6nWB2yk8pyo0adR*.7kCMdnj", 8, 8).unwrap();
        // The hash itself stores the mean color, here #979695.
        let mean = i.pixels().iter().map(|c| u32::from(c.g())).sum::<u32>() / 64;
        assert!(mean.abs_diff(0x96) < 20, "{mean}");
        for bad in ["", "L", "LEHV6nWB2yk8", "LEHV6nWB2yk8pyo0adR*.7kCMdn\u{e4}"] {
            assert!(blurhash(bad, 8, 8).is_none());
        }
    }

    #[test]
    fn cover_keeps_aspect() {
        let uv = cover(
            [200, 100],
            Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 50.0)),
        );
        assert_eq!((uv.width(), uv.height(), uv.left()), (0.5, 1.0, 0.25));
    }
}
