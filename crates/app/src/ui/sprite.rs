//! Draws pets from the frames of their pack: hard pixels at a whole number of screen pixels each,
//! feet always at the same place, whatever a frame's own size is.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::PathBuf;

use eframe::egui::{
    Color32, Context, Mesh, Painter, Pos2, Shape, TextureHandle, TextureOptions, Vec2, pos2, vec2,
};

use crate::pet::Choice;
use crate::pet::pack::{self, Atlas, Manifest, Pack, Problem};
use crate::task::{Load, Rt};

/// Textures of pets nobody looked at for this long go.
const STALE: f64 = 20.0;

struct Look {
    atlas: Load<Atlas>,
    texture: Option<TextureHandle>,
    used: f64,
}

/// The packs there are and the textures of the pets on screen.
pub struct Shelf {
    dir: PathBuf,
    packs: Load<Vec<Pack>>,
    looks: HashMap<Choice, Look>,
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            dir: crate::config::pets_dir(),
            packs: Load::Idle,
            looks: HashMap::new(),
        }
    }
}

fn blocking<T: Send + 'static>(rt: &Rt, work: impl FnOnce() -> T + Send + 'static) -> Load<T> {
    rt.load(async move {
        tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| gstream_api::Error::Interrupted)
    })
}

impl Shelf {
    /// Everything there is, empty until it was read. Call once per frame.
    pub fn packs(&mut self, rt: &Rt) -> Vec<Pack> {
        if self.packs.is_idle() {
            let dir = self.dir.clone();
            self.packs = blocking(rt, move || pack::all(&dir));
        }
        self.packs.poll();
        self.packs.ready().cloned().unwrap_or_default()
    }

    /// The folder was read and no pack was found, which builds without a built-in pet start with.
    pub fn none(&self) -> bool {
        self.packs.ready().is_some_and(Vec::is_empty)
    }

    pub fn install(&self, rt: &Rt, file: PathBuf) -> Load<Result<Manifest, Problem>> {
        let dir = self.dir.clone();
        blocking(rt, move || pack::install(&file, &dir))
    }

    pub fn remove(&mut self, p: &Pack) -> Result<(), Problem> {
        pack::remove(p, &self.dir)?;
        self.reload();
        Ok(())
    }

    /// Reads the packs again after one was added or removed.
    pub fn reload(&mut self) {
        self.packs = Load::Idle;
        self.looks.clear();
    }

    /// Gives the textures back while nobody can see them.
    pub fn release(&mut self) {
        self.looks.clear();
    }

    fn look(&mut self, ctx: &Context, rt: &Rt, pack: &Pack, pet: &str) -> Option<&Look> {
        let now = ctx.input(|i| i.time);
        self.looks.retain(|_, l| now - l.used < STALE);
        let key = Choice::new(&pack.manifest.id, pet);
        let look = self.looks.entry(key).or_insert_with(|| {
            let (pack, pet) = (pack.clone(), pet.to_owned());
            Look {
                atlas: blocking(rt, move || {
                    pack::atlas(&pack, &pet).unwrap_or_else(|e| {
                        log::warn!("a pet can't be drawn: {}", e.text());
                        Atlas::nothing()
                    })
                }),
                texture: None,
                used: now,
            }
        });
        look.used = now;
        look.atlas.poll();
        if look.texture.is_none()
            && let Load::Ready(atlas) = &mut look.atlas
        {
            let image = atlas.take_image();
            look.texture = Some(ctx.load_texture("pet", image, TextureOptions::NEAREST));
        }
        look.texture.is_some().then_some(look)
    }
}

/// How one frame is placed.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// Where the feet are.
    pub feet: Pos2,
    /// Points per pixel of the picture.
    pub scale: f32,
    pub mirrored: bool,
    /// Radians around `pivot`, for swinging in the hand.
    pub tilt: f32,
    pub pivot: Pos2,
    /// Positive is flat and wide, negative long.
    pub squash: f32,
    pub opacity: f32,
    /// Between two breaths: the upper body is one pixel lower.
    pub low: bool,
}

impl Place {
    pub fn standing(feet: Pos2, scale: f32) -> Self {
        Self {
            feet,
            scale,
            mirrored: false,
            tilt: 0.0,
            pivot: feet,
            squash: 0.0,
            opacity: 1.0,
            low: false,
        }
    }
}

/// `percent` as points per pixel, so that every pixel covers the same number of screen pixels.
pub fn scale(ctx: &Context, percent: u32) -> f32 {
    whole(ctx.pixels_per_point(), percent)
}

fn whole(density: f32, percent: u32) -> f32 {
    (2.6 * percent as f32 / 100.0 * density).round().max(1.0) / density
}

/// The four corners on screen, from the top left clockwise.
fn corners(m: &Manifest, animation: usize, f: pack::Frame, at: Place) -> [Pos2; 4] {
    let a = &m.animations[animation];
    let center = a.center.unwrap_or(m.center);
    let (left, top) = (f.offset[0] as f32 - center, f.offset[1] as f32 - a.ground);
    let (right, bottom) = (left + f.size[0] as f32, top + f.size[1] as f32);
    let (sin, cos) = at.tilt.sin_cos();
    [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| {
        let x = if at.mirrored { -x } else { x };
        let v = vec2(x * (1.0 + at.squash * 0.8), y * (1.0 - at.squash)) * at.scale;
        let from = at.feet + v - at.pivot;
        at.pivot + vec2(from.x * cos - from.y * sin, from.x * sin + from.y * cos)
    })
}

/// The parts of a frame while it breathes out: everything above the belly moves down by one row,
/// which hides the row below it. Whole pixels, so it stays as sharp as before.
fn breathed(f: pack::Frame) -> [pack::Frame; 2] {
    let cut = (f.size[1] * 3 / 5).clamp(2, f.size[1].max(2));
    let (mut upper, mut lower) = (f, f);
    upper.size[1] = cut - 1;
    upper.offset[1] += 1;
    lower.at[1] += cut;
    lower.offset[1] += cut;
    lower.size[1] = f.size[1].saturating_sub(cut);
    [upper, lower]
}

/// Draws one frame. False while its pictures are still being read.
pub fn draw(
    p: &Painter,
    shelf: &mut Shelf,
    rt: &Rt,
    (pack, pet): (&Pack, &str),
    (animation, frame): (usize, usize),
    at: Place,
) -> bool {
    let ctx = p.ctx().clone();
    let Some(look) = shelf.look(&ctx, rt, pack, pet) else {
        return false;
    };
    let (Some(texture), Some(atlas)) = (&look.texture, look.atlas.ready()) else {
        return false;
    };
    paint(p, texture, atlas, &pack.manifest, (animation, frame), at);
    true
}

/// The same for pictures that are on the graphics card already.
pub fn paint(
    p: &Painter,
    texture: &TextureHandle,
    atlas: &Atlas,
    m: &Manifest,
    (animation, frame): (usize, usize),
    mut at: Place,
) {
    let f = atlas.frame(m.animations[animation].cells[frame]);
    if f.size[0] == 0 {
        return;
    }
    if at.tilt == 0.0 && at.squash == 0.0 {
        // On whole pixels, or rows of the picture would get different heights.
        let density = p.ctx().pixels_per_point();
        let round = |v: f32| (v * density).round() / density;
        at.feet = pos2(round(at.feet.x), round(at.feet.y));
    }
    let [w, h] = texture.resolution();
    let uv = |x: u32, y: u32| pos2(x as f32 / w as f32, y as f32 / h as f32);
    let tint = Color32::WHITE.gamma_multiply(at.opacity);
    let mut mesh = Mesh::with_texture(texture.id());
    let parts = if at.low && f.size[1] > 4 {
        breathed(f).to_vec()
    } else {
        vec![f]
    };
    for f in parts {
        let (x, y) = (f.at[0], f.at[1]);
        let (r, b) = (x + f.size[0], y + f.size[1]);
        let uvs = [uv(x, y), uv(r, y), uv(r, b), uv(x, b)];
        let first = mesh.vertices.len() as u32;
        for (pos, uv) in corners(m, animation, f, at).into_iter().zip(uvs) {
            mesh.vertices.push(eframe::egui::epaint::Vertex {
                pos,
                uv,
                color: tint,
            });
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    p.add(Shape::mesh(mesh));
}

/// The shadow on the ground.
pub fn ground(p: &Painter, center: Pos2, radius: Vec2, strength: f32) {
    const SIDES: usize = 32;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::from_black_alpha((150.0 * strength) as u8));
    for side in 0..SIDES {
        let a = side as f32 / SIDES as f32 * TAU;
        let at = center + vec2(a.cos() * radius.x, a.sin() * radius.y);
        mesh.colored_vertex(at, Color32::TRANSPARENT);
    }
    for side in 0..SIDES {
        let next = (side + 1) % SIDES;
        mesh.add_triangle(0, 1 + side as u32, 1 + next as u32);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::pack::Role;

    #[test]
    fn pixels_stay_whole_at_every_density() {
        for density in [1.0, 1.25, 1.5, 1.75, 2.0, 2.4] {
            for percent in [50, 60, 100, 130, 150, 200, 300] {
                let on_screen = whole(density, percent) * density;
                assert!((on_screen - on_screen.round()).abs() < 1e-4 && on_screen >= 1.0);
            }
        }
    }

    #[test]
    fn breathing_keeps_the_feet_and_leaves_no_gap() {
        let f = pack::Frame {
            at: [10, 20],
            size: [30, 25],
            offset: [3, 7],
        };
        let [upper, lower] = breathed(f);
        // The last row of the upper part touches the lower one, whose end stays.
        assert_eq!(upper.offset[1] + upper.size[1], lower.offset[1]);
        assert_eq!(lower.offset[1] + lower.size[1], f.offset[1] + f.size[1]);
        assert_eq!((upper.at, upper.offset[1]), (f.at, f.offset[1] + 1));
        assert_eq!(lower.at[1] - f.at[1], lower.offset[1] - f.offset[1]);
    }

    /// Feet must not jump when one animation follows another.
    #[test]
    fn feet_stay_on_the_ground() {
        for pack in pack::all(std::path::Path::new("does-not-exist")) {
            let m = &pack.manifest;
            for pet in &m.pets {
                let atlas = pack::atlas(&pack, &pet.id).unwrap();
                let at = Place::standing(pos2(100.0, 200.0), 2.0);
                for (i, a) in m.animations.iter().enumerate() {
                    let still = [Role::Rest, Role::Sleep, Role::Idle, Role::Eat]
                        .iter()
                        .any(|r| a.is(*r));
                    let f = atlas.frame(a.cells[0]);
                    let bottom = corners(m, i, f, at)[2].y;
                    if still {
                        assert!((bottom - 200.0).abs() <= 2.0, "{}: {bottom}", a.id);
                    }
                    // Mirrored it stands at the same place.
                    let turned = Place {
                        mirrored: true,
                        ..at
                    };
                    let (l, r) = (corners(m, i, f, at), corners(m, i, f, turned));
                    assert!((l[0].x + r[0].x - 200.0).abs() < 0.01);
                    assert_eq!(l[2].y, r[2].y);
                }
            }
        }
    }
}
