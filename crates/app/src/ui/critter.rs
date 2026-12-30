//! Draws the pet so that it looks round: every part is lit from the top left, casts a shadow on
//! the ground, and the face turns towards what it looks at. No textures, only shaded meshes.
//! The jellyfish of the AMOLED theme has its body in `jelly`.

mod jelly;

use std::f32::consts::{PI, TAU};

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};
use egui::epaint::CubicBezierShape;

use super::cute;
use crate::pet::{Accessory, Coat, Eyes, Mood, PetConfig, Species};
use crate::theme::{self, Theme, alpha, semibold};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The colors of one animal.
#[derive(Clone, Copy)]
pub struct Look {
    species: Species,
    fur: Color32,
    /// Chest, muzzle and paws.
    light: Color32,
    /// Ears, legs and tail where they differ from the rest.
    points: Color32,
    /// Spots on top of the fur.
    patches: [Option<Color32>; 2],
    inner_ear: Color32,
    nose: Color32,
    eyes: Color32,
    rim: Color32,
    /// Blush and sparkles.
    cute: bool,
    accessory: Accessory,
    band: Color32,
    shadow: bool,
    dog_theme: bool,
}

fn eye_color(e: Eyes) -> Color32 {
    match e {
        Eyes::Theme | Eyes::Green => rgb(130, 214, 120),
        Eyes::Amber => rgb(255, 188, 66),
        Eyes::Blue => rgb(112, 186, 255),
        Eyes::Pink => rgb(255, 118, 184),
        Eyes::Lilac => rgb(196, 142, 255),
    }
}

pub fn look(cfg: &PetConfig, theme: Theme) -> Look {
    let nekora = theme == Theme::Nekora;
    let biscuit = theme == Theme::Biscuit;
    let species = cfg.species.of(theme);
    let jelly = species == Species::Jelly;
    let pink = rgb(255, 128, 190);
    let white = rgb(255, 255, 255);
    // Fur, light parts, ears and tail, spots.
    type Coating = (Color32, Color32, Option<Color32>, [Option<Color32>; 2]);
    let plain = |fur, light| (fur, light, None, [None, None]);
    let (fur, light, points, patches): Coating = match cfg.coat {
        Coat::Theme if nekora => (
            rgb(255, 214, 233),
            rgb(255, 246, 251),
            None,
            [Some(rgb(255, 150, 200)), None],
        ),
        Coat::Theme if jelly => plain(rgb(96, 190, 255), rgb(190, 250, 255)),
        Coat::Theme if biscuit && species == Species::Dog => (
            rgb(178, 112, 60),
            rgb(250, 226, 192),
            Some(rgb(122, 72, 38)),
            [Some(rgb(112, 66, 36)), None],
        ),
        Coat::Theme => match species {
            Species::Cat => plain(rgb(46, 44, 52), rgb(246, 244, 240)),
            Species::Bunny => plain(rgb(236, 228, 220), white),
            Species::Dog => plain(rgb(222, 164, 92), rgb(255, 236, 208)),
            Species::Fox => plain(rgb(236, 116, 46), rgb(255, 244, 232)),
            Species::Panda => plain(rgb(242, 242, 244), white),
            Species::Theme | Species::Jelly => plain(rgb(96, 190, 255), white),
        },
        Coat::Tuxedo => plain(rgb(46, 44, 52), rgb(246, 244, 240)),
        Coat::Snow => plain(rgb(236, 236, 242), white),
        Coat::Ginger => (
            rgb(232, 142, 62),
            rgb(255, 232, 204),
            None,
            [Some(rgb(190, 100, 40)), None],
        ),
        Coat::Gray => plain(rgb(136, 140, 156), rgb(228, 230, 238)),
        Coat::Midnight => plain(rgb(64, 52, 100), rgb(200, 186, 244)),
        Coat::Sakura => (
            rgb(255, 164, 204),
            rgb(255, 236, 246),
            Some(rgb(255, 126, 182)),
            [None, None],
        ),
        Coat::Calico => (
            rgb(246, 240, 232),
            white,
            None,
            [Some(rgb(232, 138, 58)), Some(rgb(70, 56, 58))],
        ),
        Coat::Siamese => (
            rgb(238, 224, 200),
            rgb(250, 242, 228),
            Some(rgb(96, 68, 58)),
            [None, None],
        ),
    };
    let panda = species == Species::Panda;
    let points = points.unwrap_or(if panda { rgb(48, 44, 56) } else { fur });
    let accessory = match cfg.accessory {
        Accessory::Theme if nekora => Accessory::Bow,
        Accessory::Theme if biscuit => Accessory::Collar,
        Accessory::Theme => Accessory::None,
        other => other,
    };
    Look {
        species,
        fur,
        light,
        points,
        patches,
        inner_ear: if nekora { pink } else { rgb(228, 148, 160) },
        dog_theme: biscuit,
        nose: if matches!(species, Species::Dog | Species::Fox | Species::Panda) {
            rgb(56, 44, 52)
        } else {
            rgb(246, 128, 160)
        },
        eyes: if nekora && cfg.eyes == Eyes::Theme {
            eye_color(Eyes::Pink)
        } else {
            eye_color(cfg.eyes)
        },
        // Black fur needs an edge on a black page.
        rim: if nekora {
            rgb(214, 120, 176)
        } else if biscuit {
            rgb(196, 140, 92)
        } else {
            rgb(112, 112, 124)
        },
        cute: nekora || biscuit,
        accessory,
        band: if nekora {
            pink
        } else if biscuit {
            rgb(198, 66, 52)
        } else {
            rgb(222, 68, 82)
        },
        shadow: cfg.shadow,
    }
}

/// One moment of the animal.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub mood: Mood,
    /// Seconds in this mood.
    pub t: f32,
    /// How far through it.
    pub k: f32,
    /// Where it looks, -1 to 1.
    pub gaze: Vec2,
    pub moving: bool,
    /// Radians around `pivot`, for swinging in the hand.
    pub tilt: f32,
    /// Where it turns, as a part of the square.
    pub pivot: Vec2,
    /// How far soft parts trail, as a part of the square.
    pub sway: Vec2,
    /// Positive is flat and wide, negative long.
    pub squash: f32,
}

impl Pose {
    /// Sitting still.
    pub fn still(mood: Mood, gaze: Vec2) -> Self {
        Self {
            mood,
            t: 0.0,
            k: 0.0,
            gaze,
            moving: false,
            tilt: 0.0,
            pivot: vec2(0.5, 0.96),
            sway: Vec2::ZERO,
            squash: 0.0,
        }
    }
}

// --- Shading ---

/// Where the light comes from: top left, a bit in front.
const LIGHT: [f32; 3] = [-0.46, -0.62, 0.64];

/// `base` as it looks where the surface faces `n`.
fn lit(base: Color32, n: [f32; 3]) -> Color32 {
    let d = (n[0] * LIGHT[0] + n[1] * LIGHT[1] + n[2] * LIGHT[2]).max(0.0);
    // Shadows lean towards violet, which looks softer than gray.
    let dark = base.lerp_to_gamma(rgb(36, 14, 50), 0.46);
    let body = dark.lerp_to_gamma(base, (d * 1.35).min(1.0));
    body.lerp_to_gamma(Color32::WHITE, d.powi(14) * 0.34 + d * 0.05)
}

/// A lit ellipsoid seen from the front.
fn ball(p: &Painter, center: Pos2, radius: Vec2, angle: f32, base: Color32, edge: Color32) {
    const RINGS: usize = 6;
    const SIDES: usize = 36;
    let (sin, cos) = angle.sin_cos();
    let at = |x: f32, y: f32| {
        let (x, y) = (x * radius.x, y * radius.y);
        center + vec2(x * cos - y * sin, x * sin + y * cos)
    };
    let normal = |x: f32, y: f32| {
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        [x * cos - y * sin, x * sin + y * cos, z]
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, lit(base, [0.0, 0.0, 1.0]));
    for ring in 1..=RINGS {
        // Closer together towards the edge, where the shade changes fastest.
        let r = 1.0 - (1.0 - ring as f32 / RINGS as f32).powf(1.6);
        for side in 0..SIDES {
            let a = side as f32 / SIDES as f32 * TAU;
            let (x, y) = (a.cos() * r, a.sin() * r);
            mesh.colored_vertex(at(x, y), lit(base, normal(x, y)));
        }
    }
    let index = |ring: usize, side: usize| (1 + (ring - 1) * SIDES + side % SIDES) as u32;
    for side in 0..SIDES {
        mesh.add_triangle(0, index(1, side), index(1, side + 1));
        for ring in 1..RINGS {
            let (a, b) = (index(ring, side), index(ring, side + 1));
            let (c, d) = (index(ring + 1, side), index(ring + 1, side + 1));
            mesh.add_triangle(a, c, d);
            mesh.add_triangle(a, d, b);
        }
    }
    p.add(Shape::mesh(mesh));
    // Smooths the outline, which a mesh alone doesn't.
    let outline = (0..SIDES)
        .map(|side| {
            let a = side as f32 / SIDES as f32 * TAU;
            at(a.cos(), a.sin())
        })
        .collect();
    p.add(Shape::closed_line(outline, Stroke::new(1.0, edge)));
}

/// The shadow on the ground.
fn ground(p: &Painter, center: Pos2, radius: Vec2, strength: f32) {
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

/// A pointed ear, lighter on the side of the light.
fn point(p: &Painter, corners: [Pos2; 3], base: Color32, edge: Color32) {
    let mut mesh = Mesh::default();
    let shades = [[-0.7, -0.2, 0.69], [-0.2, -0.8, 0.57], [0.6, 0.1, 0.79]];
    for (at, n) in corners.into_iter().zip(shades) {
        mesh.colored_vertex(at, lit(base, n));
    }
    mesh.add_triangle(0, 1, 2);
    p.add(Shape::mesh(mesh));
    p.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.0, edge)));
}

/// A tube along a curve: edge, shade, body and a streak of light.
fn tube(p: &Painter, curve: [Pos2; 4], width: f32, base: Color32, edge: Color32) {
    let shade = base.lerp_to_gamma(rgb(36, 14, 50), 0.4);
    let glint = base.lerp_to_gamma(Color32::WHITE, 0.24);
    let off = vec2(-0.1, -0.13) * width;
    for (color, width, moved) in [
        (edge, width + 2.0, Vec2::ZERO),
        (shade, width, Vec2::ZERO),
        (base, width * 0.72, off),
        (glint, width * 0.22, off * 2.0),
    ] {
        let points = curve.map(|at| at + moved);
        p.add(CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::new(width, color),
        ));
        // Round ends.
        p.circle_filled(points[0], width * 0.46, color);
        p.circle_filled(points[3], width * 0.46, color);
    }
}

// --- The animal ---

/// Places parts on a 100 × 100 grid and bends them around the point between the feet, for
/// stretching, squashing and jumping.
#[derive(Clone, Copy)]
struct Body {
    min: Pos2,
    s: f32,
    wide: f32,
    tall: f32,
    /// Off the ground, in grid units.
    jump: f32,
    /// Turned by this around `pivot`, which is on the grid.
    tilt: f32,
    pivot: Vec2,
}

impl Body {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        let x = 50.0 + (x - 50.0) * self.wide;
        let y = 96.0 + (y - 96.0) * self.tall - self.jump;
        let turned = self.turned(vec2(x, y) - self.pivot);
        self.min + (self.pivot + turned) * self.s
    }

    fn turned(&self, v: Vec2) -> Vec2 {
        let (sin, cos) = self.tilt.sin_cos();
        vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
    }

    /// A small step from a point that is on screen already, turned with the body.
    fn off(&self, c: Pos2, x: f32, y: f32) -> Pos2 {
        c + self.turned(vec2(x, y)) * self.s
    }

    fn size(&self, rx: f32, ry: f32) -> Vec2 {
        vec2(rx * self.wide, ry * self.tall) * self.s
    }
}

/// Draws into `rect`, which is a square.
pub fn draw(p: &Painter, rect: Rect, look: Look, pose: Pose) {
    let s = rect.width() / 100.0;
    let mood = pose.mood;
    // Without motion every mood is a still picture from its middle.
    let (t, k) = if pose.moving {
        (pose.t, pose.k)
    } else {
        (0.0, 0.5)
    };
    let walking = matches!(mood, Mood::Walk(..)) && pose.moving;
    let dancing = mood == Mood::Dance && pose.moving;
    let asleep = mood == Mood::Sleep;
    // Rises and falls once.
    let swell = (k * PI).sin().max(0.0);
    let (mut wide, mut tall, mut jump) = (1.0, 1.0, 0.0);
    let mut lean = 0.0;
    let held = mood == Mood::Held;
    let dizzy = mood == Mood::Dizzy;
    let sway = pose.sway * 100.0;
    let mut tilt = pose.tilt;
    let mut pivot = pose.pivot * 100.0;
    if mood == Mood::Trick && pose.moving {
        // Once around, slowing down at both ends.
        tilt += TAU * k * k * (3.0 - 2.0 * k);
        pivot = vec2(50.0, 62.0);
        jump = swell * 14.0;
    }
    if dizzy && pose.moving {
        lean = (t * 6.0).sin() * 3.5 * (1.0 - k);
    }
    if walking {
        jump = (t * 14.0).sin().abs() * 2.5;
    } else if dancing {
        jump = (t * 8.0).sin().abs() * 4.0;
        lean = (t * 4.0).sin() * 3.0;
    }
    match mood {
        Mood::Jump => {
            jump = swell * 17.0;
            // Flat at take-off and landing, long in the air.
            let squash = (1.0 - (k * 6.0).min((1.0 - k) * 6.0)).max(0.0);
            tall = 1.0 + swell * 0.08 - squash * 0.14;
            wide = 1.0 - swell * 0.05 + squash * 0.1;
        }
        Mood::Stretch => {
            tall = 1.0 - swell * 0.16;
            wide = 1.0 + swell * 0.17;
        }
        Mood::Yawn => tall = 1.0 + swell * 0.05,
        _ => {}
    }
    wide *= 1.0 + pose.squash * 0.8;
    tall *= 1.0 - pose.squash;
    let body = Body {
        min: rect.min,
        s,
        wide,
        tall,
        jump,
        tilt,
        pivot,
    };
    // The head moves more than the feet.
    let head_y =
        if asleep { 52.0 } else { 42.0 } + swell * if mood == Mood::Stretch { 6.0 } else { 0.0 };
    let turn = vec2(pose.gaze.x * 3.4, pose.gaze.y * 2.4);
    let at = |x: f32, y: f32| body.at(x, y);
    let head = |x: f32, y: f32| body.at(x + lean, y);
    let face = |x: f32, y: f32| body.at(x + lean + turn.x, y + turn.y);
    let edge = |fill: Color32| fill.lerp_to_gamma(look.rim, 0.62);
    let part = |c: Pos2, rx: f32, ry: f32, angle: f32, fill: Color32| {
        ball(p, c, body.size(rx, ry), angle + body.tilt, fill, edge(fill));
    };
    let flat = |c: Pos2, rx: f32, ry: f32, fill: Color32| {
        p.add(egui::epaint::EllipseShape {
            center: c,
            radius: body.size(rx, ry),
            fill,
            stroke: Stroke::NONE,
            angle: body.tilt,
        });
    };
    let curve = |points: [Pos2; 4], color: Color32, width: f32| {
        p.add(CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::new(width * s, color),
        ));
    };

    if look.shadow && !held {
        let lifted = 1.0 - (jump / 30.0).min(0.6);
        ground(
            p,
            rect.min + vec2(50.0, 96.0) * s,
            vec2(38.0 * wide, 7.0) * s * lifted,
            lifted,
        );
    }

    let jellyfish = look.species == Species::Jelly;
    if jellyfish {
        jelly::body(
            p,
            &body,
            &look,
            jelly::Motion {
                t,
                swell,
                mood,
                lean,
                head_y,
                turn,
                sway,
                moving: pose.moving,
            },
        );
    }
    // Tail, behind everything.
    let swish = match mood {
        Mood::Tail if pose.moving => (k * TAU).sin() * 9.0,
        Mood::Happy | Mood::Dance | Mood::Play if pose.moving => (t * 9.0).sin() * 8.0,
        _ => 0.0,
    } + sway.x * 1.3;
    match look.species {
        Species::Theme | Species::Jelly => {}
        Species::Cat => {
            let tail = if asleep {
                [
                    at(74.0, 84.0),
                    at(96.0, 92.0),
                    at(70.0, 100.0),
                    at(40.0, 92.0),
                ]
            } else {
                [
                    at(70.0, 84.0),
                    at(95.0, 90.0),
                    at(96.0 + swish, 66.0),
                    at(83.0 + swish * 1.4, 50.0),
                ]
            };
            tube(p, tail, 9.0 * s, look.points, edge(look.points));
        }
        Species::Fox => {
            part(at(78.0, 80.0), 15.0, 13.0, -0.5, look.points);
            part(
                at(86.0 + swish * 0.5, 67.0),
                12.0,
                17.0,
                0.5 + swish / 40.0,
                look.points,
            );
            part(at(90.0 + swish, 55.0), 7.0, 9.0, 0.6, look.light);
        }
        Species::Dog => {
            let tail = [
                at(72.0, 76.0),
                at(84.0, 74.0),
                at(88.0 + swish, 66.0),
                at(86.0 + swish * 1.4, 56.0),
            ];
            tube(p, tail, 8.0 * s, look.points, edge(look.points));
        }
        Species::Bunny => part(at(77.0 + swish * 0.3, 78.0), 9.0, 9.0, 0.0, look.light),
        Species::Panda => part(at(76.0 + swish * 0.3, 80.0), 7.0, 7.0, 0.0, look.points),
    }

    // Haunches, body and chest.
    let (body_y, body_tall) = if asleep { (79.0, 16.0) } else { (73.0, 22.0) };
    for side in [-1.0_f32, 1.0].into_iter().filter(|_| !jellyfish) {
        let fill = if look.species == Species::Panda {
            look.points
        } else {
            look.fur
        };
        part(at(50.0 + side * 20.0, 83.0), 12.0, 12.0, 0.0, fill);
    }
    if !jellyfish {
        part(
            at(50.0 + lean * 0.4, body_y),
            26.0,
            body_tall,
            0.0,
            look.fur,
        );
    }
    if let Some(c) = look.patches[0].filter(|_| !jellyfish) {
        part(at(63.0, body_y - 7.0), 8.0, 9.0, 0.5, c);
    }
    if let Some(c) = look.patches[1].filter(|_| !jellyfish) {
        part(at(34.0, body_y + 2.0), 7.0, 8.0, -0.4, c);
    }
    if !jellyfish {
        part(
            at(50.0 + lean * 0.5, body_y + 5.0),
            13.0,
            body_tall - 9.0,
            0.0,
            look.light,
        );
    }

    // Front paws. One may be busy.
    let paw_color = if look.species == Species::Panda {
        look.points
    } else {
        look.light
    };
    let paw = |c: Pos2| {
        part(c, 9.0, 6.0, 0.0, paw_color);
        for dx in [-3.0, 0.0, 3.0] {
            p.line_segment(
                [body.off(c, dx, 1.5), body.off(c, dx, 5.0)],
                Stroke::new(s.max(0.8), alpha(look.rim, 0.8)),
            );
        }
    };
    let busy = matches!(mood, Mood::Groom | Mood::Wave);
    for (side, x, phase) in [(-1.0, 38.0, 0.0), (1.0, 62.0, PI)] {
        if jellyfish || (busy && side > 0.0) {
            continue;
        }
        let step = if walking {
            (t * 14.0 + phase).sin().max(0.0) * -4.0
        } else if mood == Mood::Play && side < 0.0 {
            (t * 9.0).sin().max(0.0) * -7.0
        } else {
            0.0
        };
        let reach = if mood == Mood::Stretch {
            side * swell * 7.0
        } else {
            0.0
        };
        // Dangling when carried.
        let (hang_x, hang_y) = if held {
            (sway.x * 0.8 + side * -2.0, 4.0 + sway.y * 0.6)
        } else {
            (0.0, 0.0)
        };
        paw(at(x + reach + hang_x, 92.0 + step + hang_y));
    }

    // Ears.
    let ear_fur = |dir: f32| match look.patches {
        [Some(c), _] if dir > 0.0 => c,
        [_, Some(c)] if dir < 0.0 => c,
        _ => look.points,
    };
    let drop = if asleep { 5.0 } else { 0.0 };
    // Ears turn a little against the face, as on a head that turns.
    let ear = |x: f32, y: f32| body.at(x + lean - turn.x * 0.45, y - turn.y * 0.3);
    for dir in [-1.0_f32, 1.0] {
        let fur = ear_fur(dir);
        // The tips trail behind, the roots stay on the head.
        let e = |x: f32, y: f32| {
            let soft = (-y / 34.0).clamp(0.0, 1.0);
            ear(50.0 + dir * x + sway.x * soft, head_y + y + sway.y * soft)
        };
        match look.species {
            Species::Cat | Species::Fox => {
                let high = if look.species == Species::Fox {
                    5.0
                } else {
                    0.0
                };
                point(
                    p,
                    [e(27.0, -4.0), e(28.0, -34.0 - high + drop), e(4.0, -20.0)],
                    fur,
                    edge(fur),
                );
                point(
                    p,
                    [e(22.5, -11.0), e(24.0, -27.0 - high + drop), e(10.0, -18.0)],
                    look.inner_ear,
                    edge(look.inner_ear),
                );
                if look.species == Species::Fox {
                    let dark = rgb(70, 40, 40);
                    point(
                        p,
                        [
                            e(28.0, -25.0),
                            e(28.0, -34.0 - high + drop),
                            e(20.0, -30.0 + drop),
                        ],
                        dark,
                        dark,
                    );
                }
            }
            Species::Bunny => {
                // One ear flops now and then.
                let flop = if asleep || (mood == Mood::Tail && dir > 0.0) {
                    0.9 * swell.max(f32::from(u8::from(asleep)))
                } else {
                    0.0
                };
                let tilt = dir * (0.2 + flop);
                let c = e(14.0 + flop * 10.0, -34.0 + flop * 12.0);
                part(c, 8.0, 19.0, tilt, fur);
                part(c, 3.8, 14.0, tilt, look.inner_ear);
            }
            Species::Panda => {
                part(e(22.0, -19.0 + drop * 0.4), 11.0, 11.0, 0.0, fur);
                part(
                    e(22.0, -18.0 + drop * 0.4),
                    5.0,
                    5.0,
                    0.0,
                    look.inner_ear.lerp_to_gamma(fur, 0.6),
                );
            }
            // A dog's ears hang in front of the head, so they come later.
            Species::Dog | Species::Jelly | Species::Theme => {}
        }
    }

    // Head.
    if !jellyfish {
        part(head(50.0, head_y), 30.0, 26.0, 0.0, look.fur);
    }
    if let Some(c) = look.patches[0].filter(|_| !jellyfish) {
        part(head(63.0, head_y - 12.0), 11.0, 9.0, 0.4, c);
    }
    if let Some(c) = look.patches[1].filter(|_| !jellyfish) {
        part(head(36.0, head_y - 13.0), 10.0, 8.0, -0.4, c);
    }
    if look.species == Species::Dog {
        let flap = if walking || dancing {
            (t * 14.0).sin() * 0.12
        } else {
            swell * 0.1
        };
        for dir in [-1.0_f32, 1.0] {
            let fur = ear_fur(dir).lerp_to_gamma(rgb(90, 50, 30), 0.28);
            let c = ear(50.0 + dir * 28.0 + sway.x, head_y - 1.0 + sway.y);
            // Carried or shaken, they fly up.
            let fly = sway.x * 0.05 - dir * sway.y.min(0.0) * 0.06;
            part(c, 9.0, 18.0, -dir * (0.28 + flap) - fly, fur);
        }
    }
    if look.species == Species::Panda {
        for dir in [-1.0_f32, 1.0] {
            part(
                face(50.0 + dir * 13.5, head_y),
                9.5,
                11.0,
                dir * -0.5,
                look.points,
            );
        }
    }
    if look.species == Species::Fox {
        for dir in [-1.0_f32, 1.0] {
            part(
                face(50.0 + dir * 15.0, head_y + 12.0),
                13.0,
                9.0,
                dir * 0.3,
                look.light,
            );
        }
    }
    // The muzzle stands out from the head.
    let muzzle = if look.species == Species::Dog {
        (15.0, 12.0)
    } else {
        (14.0, 9.5)
    };
    if !jellyfish {
        part(
            face(50.0, head_y + 13.0),
            muzzle.0,
            muzzle.1,
            0.0,
            look.light,
        );
    }

    // Eyes.
    let closed = matches!(
        mood,
        Mood::Sleep
            | Mood::Happy
            | Mood::Blink
            | Mood::Eat
            | Mood::Yawn
            | Mood::Groom
            | Mood::Stretch
    );
    let dark = rgb(28, 18, 34);
    let lid = if look.fur.intensity() > 0.5 || look.species == Species::Panda {
        dark
    } else {
        rgb(232, 232, 240)
    };
    let lid = if look.species == Species::Panda {
        Color32::WHITE
    } else {
        lid
    };
    for dir in [-1.0_f32, 1.0] {
        let c = face(50.0 + dir * 13.0, head_y - 1.0);
        if dizzy {
            // Spirals instead of eyes.
            let spiral = (0..=28)
                .map(|i| {
                    let k = i as f32 / 28.0;
                    let a = k * TAU * 2.2 + t * 7.0 * dir;
                    body.off(c, a.cos() * k * 6.0, a.sin() * k * 6.0)
                })
                .collect();
            p.add(Shape::line(spiral, Stroke::new(1.6 * s, lid)));
            continue;
        }
        if closed {
            let happy = matches!(mood, Mood::Happy | Mood::Eat | Mood::Groom);
            let bend = if happy { -5.0 } else { 3.5 };
            curve(
                [
                    body.off(c, -6.0, 0.0),
                    body.off(c, -2.0, bend),
                    body.off(c, 2.0, bend),
                    body.off(c, 6.0, 0.0),
                ],
                lid,
                2.2,
            );
            continue;
        }
        flat(c, 7.4, 8.2, dark);
        flat(c, 6.4, 7.2, look.eyes.lerp_to_gamma(dark, 0.35));
        // The iris is brighter at the bottom, like glass.
        flat(body.off(c, 0.0, 1.8), 5.4, 4.8, look.eyes);
        let pupil = body.off(c, pose.gaze.x * 2.0, pose.gaze.y * 2.0);
        let slit = if held {
            // Startled.
            2.2
        } else if look.cute || mood == Mood::Play {
            4.2
        } else if look.species == Species::Cat || look.species == Species::Fox {
            2.4
        } else {
            4.0
        };
        flat(pupil, slit, if held { 3.4 } else { 5.4 }, dark);
        flat(body.off(pupil, 1.9, -2.6), 2.1, 2.1, Color32::WHITE);
        flat(
            body.off(pupil, -1.9, 2.6),
            1.0,
            1.0,
            alpha(Color32::WHITE, 0.9),
        );
    }
    if look.cute {
        for dir in [-1.0_f32, 1.0] {
            let c = face(50.0 + dir * 21.0, head_y + 9.0);
            for (size, a) in [(1.35, 0.14), (1.0, 0.24), (0.65, 0.3)] {
                flat(c, 6.0 * size, 3.4 * size, alpha(rgb(255, 82, 150), a));
            }
        }
    }

    // Nose, mouth and whiskers.
    let nose_y = head_y + 8.0;
    if !jellyfish {
        part(face(50.0, nose_y), 3.8, 2.7, 0.0, look.nose);
    }
    let mouth = if jellyfish {
        rgb(36, 44, 96)
    } else {
        rgb(86, 52, 76)
    };
    let gape = match mood {
        Mood::Yawn => swell,
        Mood::Held => 0.45,
        Mood::Dizzy => 0.3,
        _ => 0.0,
    };
    if gape > 0.15 {
        let c = face(50.0, nose_y + 4.0 + gape * 4.0);
        flat(c, 3.0 + gape * 3.0, 1.0 + gape * 6.0, rgb(92, 26, 58));
        flat(
            body.off(c, 0.0, 3.0 * gape),
            2.4 + gape * 1.6,
            gape * 2.6,
            rgb(255, 120, 150),
        );
    } else {
        for dir in [-1.0_f32, 1.0] {
            curve(
                [
                    face(50.0, nose_y + 2.5),
                    face(50.0, nose_y + 6.5),
                    face(50.0 + dir * 3.0, nose_y + 7.5),
                    face(50.0 + dir * 6.0, nose_y + 5.0),
                ],
                mouth,
                1.1,
            );
        }
        let tongue = match mood {
            Mood::Groom => 0.5 + 0.5 * (t * 11.0).sin(),
            Mood::Happy | Mood::Jump if look.species == Species::Dog => 1.0,
            _ => 0.0,
        };
        if tongue > 0.2 {
            part(
                face(50.0, nose_y + 7.0 + tongue * 1.5),
                3.0,
                1.5 + tongue * 2.0,
                0.0,
                rgb(255, 122, 154),
            );
        }
    }
    // A dog that is happy with its theme pants.
    if look.dog_theme && look.species == Species::Dog && mood == Mood::Rest && gape == 0.0 {
        part(face(50.0, nose_y + 8.5), 3.2, 3.0, 0.0, rgb(255, 122, 154));
    }
    if matches!(look.species, Species::Cat | Species::Bunny | Species::Fox) {
        for dir in [-1.0_f32, 1.0] {
            for (from, to) in [(9.0, 5.0), (12.0, 12.5)] {
                curve(
                    [
                        face(50.0 + dir * 17.0, head_y + from),
                        face(50.0 + dir * 24.0, head_y + from - 1.0),
                        face(50.0 + dir * 30.0, head_y + to - 1.0),
                        face(50.0 + dir * 37.0, head_y + to),
                    ],
                    alpha(look.rim, 0.95),
                    0.8,
                );
            }
        }
    }
    if look.species == Species::Bunny {
        for dir in [-1.0_f32, 1.0] {
            let c = face(50.0 + dir * 1.8, nose_y + 8.0);
            let tooth = Rect::from_center_size(c, body.size(3.2, 3.6));
            p.rect_filled(tooth, 1.0 * s, Color32::WHITE);
        }
    }

    // The paw that is washing or waving, in front of the face.
    if busy && !jellyfish {
        let c = if mood == Mood::Groom {
            face(62.0, nose_y + 9.0 + (t * 11.0).sin() * 2.5)
        } else {
            head(82.0 + (t * 10.0).sin() * 4.0, head_y + 8.0)
        };
        tube(
            p,
            [at(63.0, 82.0), at(74.0, 80.0), head(78.0, head_y + 24.0), c],
            8.0 * s,
            paw_color,
            edge(paw_color),
        );
        part(c, 8.0, 7.5, 0.0, paw_color);
        for (x, y) in [(-3.4, -2.6), (0.0, -3.8), (3.4, -2.6)] {
            flat(body.off(c, x, y), 1.4, 1.4, look.inner_ear);
        }
        flat(body.off(c, 0.0, 1.4), 3.0, 2.4, look.inner_ear);
    }

    wear(p, &body, look, lean, turn, head_y);

    match mood {
        Mood::Eat if look.species == Species::Dog => {
            let tint = rgb(246, 236, 214);
            cute::bone(p, at(18.0, 90.0), 26.0 * s, tint, -0.3);
        }
        Mood::Eat if jellyfish => {
            // Glowing plankton that drifts in.
            for i in 0..5 {
                let come = (t * 0.9 + i as f32 * 0.2).fract();
                let from = 8.0 + i as f32 * 3.0;
                let x = from + (43.0 - from) * come;
                let y = 92.0 + (head_y + 16.0 - 92.0) * come;
                flat(
                    at(x, y + (come * 9.0).sin() * 3.0),
                    2.0,
                    2.0,
                    rgb(150, 255, 214),
                );
            }
        }
        Mood::Eat => {
            // A small fish.
            let blue = rgb(130, 190, 235);
            point(
                p,
                [at(20.0, 90.0), at(32.0, 83.0), at(32.0, 97.0)],
                blue,
                edge(blue),
            );
            part(at(15.0, 90.0), 10.0, 6.0, 0.0, blue);
            flat(at(10.0, 88.5), 1.2, 1.2, dark);
        }
        Mood::Play if jellyfish => {
            // A bubble that it keeps in the air.
            let c = at(
                20.0 + (t * 2.0).sin() * 8.0,
                60.0 - (t * 4.0).sin().abs() * 26.0,
            );
            p.circle(
                c,
                10.0 * s,
                alpha(rgb(150, 220, 255), 0.16),
                Stroke::new(1.4 * s, rgb(190, 235, 255)),
            );
            p.circle_filled(c + vec2(-3.4, -3.4) * s, 2.2 * s, Color32::WHITE);
        }
        Mood::Play if look.species == Species::Dog => {
            let c = at(
                22.0 + (t * 4.5).sin() * 9.0,
                88.0 - (t * 7.0).sin().abs() * 20.0,
            );
            let felt = rgb(196, 226, 84);
            ball(p, c, Vec2::splat(9.0 * s), 0.0, felt, edge(felt));
            for side in [-1.0_f32, 1.0] {
                curve(
                    [
                        c + vec2(side * 7.0, -5.0) * s,
                        c + vec2(side * 2.0, -2.0) * s,
                        c + vec2(side * 2.0, 2.0) * s,
                        c + vec2(side * 7.0, 5.0) * s,
                    ],
                    Color32::WHITE,
                    1.2,
                );
            }
        }
        Mood::Play => {
            // A ball of yarn that rolls to and fro.
            let x = 24.0 + (t * 4.5).sin() * 10.0;
            let c = at(x, 87.0);
            let wool = if look.cute {
                rgb(255, 110, 184)
            } else {
                rgb(232, 84, 100)
            };
            ball(p, c, Vec2::splat(9.0 * s), 0.0, wool, edge(wool));
            let spin = t * 4.5;
            for i in 0..3 {
                let a = spin + i as f32 * PI / 3.0;
                let (dx, dy) = (a.cos() * 8.0 * s, a.sin() * 8.0 * s);
                curve(
                    [
                        c + vec2(dx, dy),
                        c + vec2(-dy, dx) * 0.6,
                        c + vec2(-dy, dx) * 0.2,
                        c - vec2(dx, dy),
                    ],
                    alpha(Color32::WHITE, 0.55),
                    0.9,
                );
            }
            curve(
                [
                    c + vec2(0.0, 8.0) * s,
                    at(x + 12.0, 100.0),
                    at(x + 20.0, 90.0),
                    at(x + 26.0, 95.0),
                ],
                wool,
                1.2,
            );
        }
        _ => {}
    }

    // What it says without words.
    let accent = if jellyfish {
        rgb(128, 236, 255)
    } else if look.dog_theme {
        rgb(255, 150, 90)
    } else if look.cute {
        rgb(255, 118, 184)
    } else {
        theme::red()
    };
    if dizzy {
        for i in 0..3 {
            let a = t * 5.0 + i as f32 * TAU / 3.0;
            let c = at(50.0 + a.cos() * 28.0, head_y - 30.0 + a.sin() * 7.0);
            sparkle(p, c, 5.0 * s, rgb(255, 224, 120));
        }
    }
    if matches!(mood, Mood::Happy | Mood::Dance | Mood::Jump | Mood::Trick)
        && (mood != Mood::Jump || look.cute)
    {
        for (i, x) in [16.0, 84.0, 50.0].into_iter().enumerate() {
            let rise = if !pose.moving {
                0.4
            } else if mood == Mood::Dance {
                (t * 0.7 + i as f32 * 0.33).fract()
            } else {
                (k * 1.4 - i as f32 * 0.2).clamp(0.0, 1.0)
            };
            let c = rect.min + vec2(x + (rise * 9.0).sin() * 3.0, 22.0 - rise * 22.0) * s;
            let color = alpha(accent, 1.0 - rise * 0.75);
            if jellyfish {
                sparkle(p, c, 6.0 * s, color);
            } else {
                cute::heart(p, c, 11.0 * s, color);
            }
        }
    }
    if asleep {
        for (i, size) in [11.0, 14.0, 17.0].into_iter().enumerate() {
            let n = i as f32;
            p.text(
                rect.min + vec2(78.0 + n * 8.0, 24.0 - n * 9.0) * s,
                egui::Align2::CENTER_CENTER,
                "z",
                semibold(size * s),
                theme::muted(),
            );
        }
    }
}

/// A four-pointed star.
fn sparkle(p: &Painter, center: Pos2, size: f32, color: Color32) {
    for (long, short) in [
        (vec2(size, 0.0), vec2(0.0, size * 0.28)),
        (vec2(0.0, size), vec2(size * 0.28, 0.0)),
    ] {
        p.add(Shape::convex_polygon(
            vec![center - long, center - short, center + long, center + short],
            color,
            Stroke::NONE,
        ));
    }
}

/// What it has on.
fn wear(p: &Painter, body: &Body, look: Look, lean: f32, turn: Vec2, head_y: f32) {
    let s = body.s;
    let gold = rgb(255, 208, 92);
    let band = look.band;
    let edge = |fill: Color32| fill.lerp_to_gamma(look.rim, 0.62);
    let neck = |x: f32, y: f32| body.at(50.0 + lean + x + turn.x * 0.4, head_y + 26.0 + y);
    let top = |x: f32, y: f32| body.at(50.0 + lean + x + turn.x * 0.3, head_y - 26.0 + y);
    let part = |c: Pos2, rx: f32, ry: f32, angle: f32, fill: Color32| {
        ball(p, c, body.size(rx, ry), angle + body.tilt, fill, edge(fill));
    };
    match look.accessory {
        Accessory::Collar => {
            tube(
                p,
                [
                    neck(-20.0, -6.0),
                    neck(-10.0, 3.0),
                    neck(10.0, 3.0),
                    neck(20.0, -6.0),
                ],
                4.5 * s,
                band,
                edge(band),
            );
            part(neck(0.0, 3.0), 4.8, 4.8, 0.0, gold);
        }
        Accessory::Scarf => {
            tube(
                p,
                [
                    neck(-21.0, -6.0),
                    neck(-10.0, 4.0),
                    neck(10.0, 4.0),
                    neck(21.0, -6.0),
                ],
                8.0 * s,
                band,
                edge(band),
            );
            tube(
                p,
                [
                    neck(11.0, 0.0),
                    neck(16.0, 6.0),
                    neck(14.0, 13.0),
                    neck(18.0, 18.0),
                ],
                7.0 * s,
                band,
                edge(band),
            );
        }
        Accessory::Bow => {
            for dir in [-1.0_f32, 1.0] {
                point(
                    p,
                    [
                        neck(0.0, 0.0),
                        neck(dir * 14.0, -8.0),
                        neck(dir * 14.0, 8.0),
                    ],
                    band,
                    edge(band),
                );
            }
            part(neck(0.0, 0.0), 4.0, 4.0, 0.0, band);
            if look.cute {
                cute::heart(p, neck(0.0, 9.5), 9.0 * s, gold);
            }
        }
        Accessory::Glasses => {
            let frame = Stroke::new((1.8 * s).max(1.0), gold);
            let eye = |x: f32| body.at(50.0 + lean + turn.x + x, head_y - 1.0 + turn.y);
            for dir in [-1.0_f32, 1.0] {
                p.circle(
                    eye(dir * 13.0),
                    10.0 * s,
                    alpha(Color32::WHITE, 0.08),
                    frame,
                );
            }
            p.line_segment([eye(-3.0), eye(3.0)], frame);
        }
        Accessory::Crown => {
            for x in [-9.0, 0.0, 9.0] {
                point(
                    p,
                    [top(x - 5.5, 1.0), top(x, -12.0), top(x + 5.5, 1.0)],
                    gold,
                    edge(gold),
                );
                part(top(x, -12.0), 2.0, 2.0, 0.0, gold);
            }
            part(top(0.0, 3.0), 15.0, 4.5, 0.0, gold);
            part(top(0.0, 3.0), 2.6, 2.6, 0.0, band);
        }
        Accessory::Flower => {
            let c = |x: f32, y: f32| top(19.0 + x, 9.0 + y);
            for i in 0..5 {
                let a = i as f32 / 5.0 * TAU;
                part(
                    c(a.cos() * 6.0, a.sin() * 6.0),
                    5.0,
                    5.0,
                    0.0,
                    rgb(255, 170, 214),
                );
            }
            part(c(0.0, 0.0), 4.0, 4.0, 0.0, gold);
        }
        Accessory::Headphones => {
            let strap = rgb(70, 66, 82);
            tube(
                p,
                [
                    top(-30.0, 24.0),
                    top(-30.0, -10.0),
                    top(30.0, -10.0),
                    top(30.0, 24.0),
                ],
                4.5 * s,
                strap,
                edge(strap),
            );
            for dir in [-1.0_f32, 1.0] {
                part(top(dir * 30.0, 27.0), 7.0, 10.0, 0.0, band);
            }
        }
        Accessory::PartyHat => {
            let lilac = rgb(176, 126, 255);
            point(
                p,
                [top(-12.0, 5.0), top(3.0, -20.0), top(13.0, 4.0)],
                lilac,
                edge(lilac),
            );
            for (x, y) in [(-3.0, -2.0), (5.0, -6.0), (2.0, 1.0)] {
                part(top(x, y), 1.8, 1.8, 0.0, gold);
            }
            part(top(3.0, -20.0), 4.0, 4.0, 0.0, band);
        }
        Accessory::None | Accessory::Theme => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn every_animal_can_be_drawn_in_every_mood() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let rect = Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(120.0));
        let moods = [
            Mood::Rest,
            Mood::Blink,
            Mood::Tail,
            Mood::Walk(0.0, 0.1),
            Mood::Sleep,
            Mood::Happy,
            Mood::Eat,
            Mood::Dance,
            Mood::Stretch,
            Mood::Yawn,
            Mood::Groom,
            Mood::Jump,
            Mood::Play,
            Mood::Wave,
            Mood::Held,
            Mood::Dizzy,
            Mood::Trick,
        ];
        let species = [
            Species::Theme,
            Species::Jelly,
            Species::Cat,
            Species::Bunny,
            Species::Dog,
            Species::Fox,
            Species::Panda,
        ];
        let out = ctx.run_ui(Default::default(), |ui| {
            for species in species {
                for mood in moods {
                    let cfg = PetConfig {
                        species,
                        coat: Coat::Calico,
                        accessory: Accessory::Headphones,
                        ..Default::default()
                    };
                    let pose = Pose {
                        mood,
                        t: 0.4,
                        k: 0.5,
                        gaze: vec2(1.0, -1.0),
                        moving: true,
                        tilt: 0.6,
                        sway: vec2(0.1, -0.1),
                        squash: 0.1,
                        ..Pose::still(mood, Vec2::ZERO)
                    };
                    for theme in [Theme::Amoled, Theme::Nekora, Theme::Biscuit] {
                        draw(ui.painter(), rect, look(&cfg, theme), pose);
                    }
                }
            }
        });
        assert!(!out.shapes.is_empty());
        // Nothing uploads textures here.
        let mut out = out;
        out.textures_delta.clear();
    }
}
