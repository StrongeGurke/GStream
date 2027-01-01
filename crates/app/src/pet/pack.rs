//! Pet packs: a manifest and picture sheets in a ZIP file, see `docs/PETS.md`. Packs from elsewhere
//! are untrusted. Everything is checked before a pack is used or stored, nothing from it ever
//! becomes a path, and its pictures are the only thing that is decoded.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use eframe::egui::{Color32, ColorImage};
use serde::{Deserialize, Serialize};

use crate::i18n::mark;

/// The newest format this version understands.
pub const FORMAT: u32 = 1;
pub const EXTENSION: &str = "gspet";
const MANIFEST: &str = "pet.json";

/// Limits for packs, far above what pixel art needs.
pub const MAX_FILE: u64 = 8 << 20;
const MAX_UNPACKED: u64 = 24 << 20;
const MAX_MANIFEST: u64 = 512 << 10;
const MAX_ENTRIES: usize = 24;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 12_000_000;
const MAX_PETS: usize = 16;
const MAX_ANIMATIONS: usize = 200;
const MAX_CELLS: usize = 4000;
/// How many packs can be installed.
pub const MAX_PACKS: usize = 24;

include!(concat!(env!("OUT_DIR"), "/pets.rs"));

/// Poring is fan art of a character of Gravity's Ragnarok Online. Android builds leave it out, see
/// `docs/F-DROID.md`.
#[cfg(not(target_os = "android"))]
const PORING: Option<[(&str, &[u8]); 2]> = Some([
    (
        MANIFEST,
        include_bytes!("../../../../assets/pets/poring/pet.json"),
    ),
    (
        "poring.png",
        include_bytes!("../../../../assets/pets/poring/poring.png"),
    ),
]);
#[cfg(target_os = "android")]
const PORING: Option<[(&str, &[u8]); 2]> = None;

/// Whether Poring is part of this build.
pub const HAS_PORING: bool = PORING.is_some();

/// What an animation is for. Unknown names in a manifest are ignored, so that packs can use what
/// later versions add.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// Single poses to stay in.
    Rest,
    /// Something to do while nobody does anything with it.
    Idle,
    Walk,
    Run,
    Sleep,
    /// On the way between lying and anything else.
    Settle,
    Happy,
    Eat,
    Dance,
    Groom,
    Yawn,
    Talk,
    Play,
    Wave,
    Greet,
    Trick,
    Held,
    Dizzy,
    /// Only makes sense with a frame around it.
    Stage,
}

impl Role {
    const ALL: [(&'static str, Self); 19] = [
        ("rest", Self::Rest),
        ("idle", Self::Idle),
        ("walk", Self::Walk),
        ("run", Self::Run),
        ("sleep", Self::Sleep),
        ("settle", Self::Settle),
        ("happy", Self::Happy),
        ("eat", Self::Eat),
        ("dance", Self::Dance),
        ("groom", Self::Groom),
        ("yawn", Self::Yawn),
        ("talk", Self::Talk),
        ("play", Self::Play),
        ("wave", Self::Wave),
        ("greet", Self::Greet),
        ("trick", Self::Trick),
        ("held", Self::Held),
        ("dizzy", Self::Dizzy),
        ("stage", Self::Stage),
    ];

    fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, r)| *r == self)
            .map_or("", |(n, _)| n)
    }

    /// What does instead where a pack has nothing for a role.
    fn instead(self) -> Option<Self> {
        Some(match self {
            Self::Rest | Self::Stage | Self::Settle => return None,
            Self::Run => Self::Walk,
            Self::Trick => Self::Greet,
            Self::Greet | Self::Wave | Self::Dance | Self::Talk => Self::Happy,
            Self::Happy | Self::Play | Self::Groom | Self::Yawn | Self::Eat => Self::Idle,
            Self::Idle | Self::Walk | Self::Sleep | Self::Held | Self::Dizzy => Self::Rest,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Front,
    Back,
    Left,
    Right,
}

impl Side {
    pub fn mirrored(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            other => other,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pet {
    pub id: String,
    pub name: String,
    /// File name of its pictures.
    pub sheet: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animation {
    pub id: String,
    pub name: String,
    /// Column and row of every frame, in order.
    pub cells: Vec<[u16; 2]>,
    /// Frames per second.
    pub fps: f32,
    /// Goes on until something else happens.
    pub repeat: bool,
    /// How often it runs when it doesn't repeat.
    pub rounds: u16,
    /// Animations of the same pose follow each other without a step in between.
    pub pose: String,
    pub side: Side,
    /// Where the feet are, in pixels from the top of a cell.
    pub ground: f32,
    /// The middle of the body, if it isn't that of the pack.
    pub center: Option<f32>,
    /// Pixels forward per frame, for walking.
    pub stride: f32,
    /// More for playful characters than for calm ones.
    pub lively: bool,
    pub roles: Vec<String>,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            cells: Vec::new(),
            fps: 8.0,
            repeat: false,
            rounds: 1,
            pose: String::new(),
            side: Side::Front,
            ground: 0.0,
            center: None,
            stride: 4.0,
            lively: false,
            roles: Vec::new(),
        }
    }
}

impl Animation {
    pub fn is(&self, role: Role) -> bool {
        self.roles.iter().any(|r| r == role.name())
    }

    /// One time through, in seconds.
    pub fn round(&self) -> f64 {
        self.cells.len() as f64 / f64::from(self.fps)
    }

    /// All rounds.
    pub fn seconds(&self) -> f64 {
        self.round() * f64::from(self.rounds)
    }

    /// The frame at `t` seconds, and in how many seconds the next one is due. `endless` goes on
    /// after the last round.
    pub fn at(&self, t: f64, endless: bool) -> (usize, Option<f64>) {
        let n = self.cells.len();
        let step = (t.max(0.0) * f64::from(self.fps) + 1e-6) as usize;
        let last = !self.repeat && !endless && step + 1 >= n * usize::from(self.rounds);
        if n < 2 || last {
            return (if n < 2 { 0 } else { n - 1 }, None);
        }
        let next = (step + 1) as f64 / f64::from(self.fps) - t;
        (step % n, Some(next.max(0.001)))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub format: u32,
    pub id: String,
    pub name: String,
    pub author: String,
    pub license: String,
    pub source: String,
    pub about: String,
    /// Width and height of a cell of the sheets.
    pub cell: [u32; 2],
    /// Left, top, right and bottom of the body within a cell, for the pointer and for carrying.
    pub body: [f32; 4],
    pub center: f32,
    pub pets: Vec<Pet>,
    pub animations: Vec<Animation>,
}

impl Manifest {
    pub fn pet(&self, id: &str) -> Option<&Pet> {
        self.pets.iter().find(|p| p.id == id)
    }

    /// Animations for a role, or for the closest one the pack has something for.
    pub fn of(&self, role: Role) -> Vec<usize> {
        let mut role = Some(role);
        while let Some(r) = role {
            let found: Vec<usize> = (0..self.animations.len())
                .filter(|i| self.animations[*i].is(r))
                .collect();
            if !found.is_empty() {
                return found;
            }
            role = r.instead();
        }
        vec![0]
    }

    /// The best of `among` for a side, and whether it has to be mirrored for it.
    pub fn facing(&self, among: &[usize], side: Side) -> (usize, bool) {
        let find = |s: Side| {
            among
                .iter()
                .copied()
                .find(|i| self.animations[*i].side == s)
        };
        if let Some(i) = find(side) {
            return (i, false);
        }
        if let Some(i) = find(side.mirrored()) {
            return (i, side != side.mirrored());
        }
        (among.first().copied().unwrap_or(0), false)
    }

    fn check(&self) -> Result<(), Problem> {
        if self.format == 0 || self.cell.contains(&0) {
            return Err(Problem::Manifest);
        }
        if self.format > FORMAT {
            return Err(Problem::Newer);
        }
        let short = |s: &str, max| s.chars().count() <= max && !s.chars().any(char::is_control);
        let texts = [&self.author, &self.license, &self.source, &self.about];
        let [w, h] = self.cell;
        let [left, top, right, bottom] = self.body;
        let within = |v: f32, max: u32| v.is_finite() && v >= 0.0 && v <= max as f32;
        let ok = is_id(&self.id)
            && !self.name.trim().is_empty()
            && short(&self.name, 60)
            && texts.iter().all(|t| short(t, 300))
            && w <= 512
            && h <= 512
            && within(right, w)
            && within(bottom, h)
            && within(self.center, w)
            && left >= 0.0
            && top >= 0.0
            && right - left >= 4.0
            && bottom - top >= 4.0
            && (1..=MAX_PETS).contains(&self.pets.len())
            && (1..=MAX_ANIMATIONS).contains(&self.animations.len())
            && self.animations.iter().map(|a| a.cells.len()).sum::<usize>() <= MAX_CELLS
            && unique(self.pets.iter().map(|p| &p.id))
            && unique(self.animations.iter().map(|a| &a.id));
        let pets = self
            .pets
            .iter()
            .all(|p| is_id(&p.id) && short(&p.name, 60) && is_sheet(&p.sheet));
        let animations = self.animations.iter().all(|a| {
            is_id(&a.id)
                && short(&a.name, 60)
                && short(&a.pose, 20)
                && !a.cells.is_empty()
                && (0.2..=30.0).contains(&a.fps)
                && (1..=50).contains(&a.rounds)
                && (0.0..=64.0).contains(&a.stride)
                && within(a.ground, h)
                && a.center.is_none_or(|c| within(c, w))
                && a.roles.len() <= 20
        });
        let rests = self.animations.iter().any(|a| a.is(Role::Rest));
        (ok && pets && animations && rests)
            .then_some(())
            .ok_or(Problem::Manifest)
    }
}

/// Names that are safe as a file name on their own.
fn is_id(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        // Names of devices, with any extension, on older versions of Windows.
        && !matches!(s, "con" | "prn" | "aux" | "nul")
        && !(s.len() == 4 && (s.starts_with("com") || s.starts_with("lpt")))
}

fn is_sheet(s: &str) -> bool {
    s.strip_suffix(".png").is_some_and(is_id)
}

fn unique<'a>(all: impl Iterator<Item = &'a String>) -> bool {
    let mut seen = std::collections::HashSet::new();
    all.into_iter().all(|x| seen.insert(x))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    TooLarge,
    NotAPack,
    /// A name inside of it that isn't one of a pack's files.
    Name,
    Manifest,
    Newer,
    Picture,
    BuiltIn,
    TooMany,
    Disk,
}

impl Problem {
    pub fn text(self) -> &'static str {
        match self {
            Self::TooLarge => mark("The pack is too large."),
            Self::NotAPack => mark("This file isn't a pet pack."),
            Self::Name => mark("The pack contains files that don't belong into one."),
            Self::Manifest => mark("The description inside of the pack is damaged or incomplete."),
            Self::Newer => mark("This pack needs a newer version of GStream."),
            Self::Picture => {
                mark("A picture of the pack is missing or doesn't fit its description.")
            }
            Self::BuiltIn => mark("A pack with this name is part of GStream already."),
            Self::TooMany => mark("There are too many packs. Remove one first."),
            Self::Disk => mark("The pack couldn't be saved."),
        }
    }
}

type Files = HashMap<String, Vec<u8>>;

/// Unpacks into memory. Never writes, and counts what really comes out instead of believing the
/// sizes in the archive.
fn unzip(bytes: &[u8]) -> Result<Files, Problem> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(Problem::TooLarge);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Problem::NotAPack)?;
    if zip.len() > MAX_ENTRIES {
        return Err(Problem::TooLarge);
    }
    let (mut out, mut left) = (Files::new(), MAX_UNPACKED);
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|_| Problem::NotAPack)?;
        let name = entry.name().map_err(|_| Problem::Name)?.into_owned();
        let known = name == MANIFEST || is_sheet(&name);
        if !known || !entry.is_file() || entry.is_symlink() || out.contains_key(&name) {
            return Err(Problem::Name);
        }
        let limit = left.min(if name == MANIFEST { MAX_MANIFEST } else { left });
        let mut data = Vec::new();
        entry
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|_| Problem::NotAPack)?;
        if data.len() as u64 > limit {
            return Err(Problem::TooLarge);
        }
        left -= data.len() as u64;
        out.insert(name, data);
    }
    Ok(out)
}

fn manifest(files: &Files) -> Result<Manifest, Problem> {
    let text = files.get(MANIFEST).ok_or(Problem::NotAPack)?;
    let m: Manifest = serde_json::from_slice(text).map_err(|_| Problem::Manifest)?;
    m.check()?;
    Ok(m)
}

/// Reads only the header, so that a tiny file can't ask for a huge picture.
fn check_sheet(m: &Manifest, png: &[u8]) -> Result<(), Problem> {
    let reader = image::ImageReader::with_format(Cursor::new(png), image::ImageFormat::Png);
    let (w, h) = reader.into_dimensions().map_err(|_| Problem::Picture)?;
    let too_big = w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS;
    let outside =
        m.animations.iter().flat_map(|a| &a.cells).any(|[x, y]| {
            (u32::from(*x) + 1) * m.cell[0] > w || (u32::from(*y) + 1) * m.cell[1] > h
        });
    if too_big || outside {
        return Err(Problem::Picture);
    }
    Ok(())
}

fn decode(png: &[u8]) -> Result<image::RgbaImage, Problem> {
    let mut reader = image::ImageReader::with_format(Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| Problem::Picture)?;
    Ok(image.into_rgba8())
}

/// Where a pack comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Cats,
    Poring,
    File(PathBuf),
}

impl Origin {
    pub fn built_in(&self) -> bool {
        !matches!(self, Self::File(_))
    }

    fn files(&self) -> Result<Files, Problem> {
        match self {
            Self::Cats => unzip(CATS.ok_or(Problem::NotAPack)?),
            Self::Poring => Ok(PORING
                .ok_or(Problem::NotAPack)?
                .iter()
                .map(|(n, b)| ((*n).to_owned(), b.to_vec()))
                .collect()),
            Self::File(path) => unzip(&read_limited(path)?),
        }
    }
}

fn read_limited(path: &Path) -> Result<Vec<u8>, Problem> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|_| Problem::NotAPack)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(Problem::TooLarge);
    }
    Ok(bytes)
}

#[derive(Clone, Debug)]
pub struct Pack {
    pub origin: Origin,
    pub manifest: std::sync::Arc<Manifest>,
}

/// One of the packs that are part of GStream.
pub fn built_in(origin: Origin) -> Option<Pack> {
    let manifest = origin.files().and_then(|f| manifest(&f)).ok()?;
    Some(Pack {
        origin,
        manifest: std::sync::Arc::new(manifest),
    })
}

/// Everything there is: the built-in packs first, then what somebody added. Files that broke since
/// are skipped with a note in the log. Reads files, so not for the UI thread.
pub fn all(dir: &Path) -> Vec<Pack> {
    let mut out: Vec<Pack> = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .collect();
    files.sort();
    files.truncate(MAX_PACKS);
    let origins = [Origin::Cats, Origin::Poring].into_iter();
    for origin in origins.chain(files.into_iter().map(Origin::File)) {
        let missing = match origin {
            Origin::Cats => CATS.is_none(),
            Origin::Poring => !HAS_PORING,
            Origin::File(_) => false,
        };
        if missing {
            continue;
        }
        match origin.files().and_then(|f| manifest(&f)) {
            Ok(m) if out.iter().all(|p| p.manifest.id != m.id) => out.push(Pack {
                origin,
                manifest: std::sync::Arc::new(m),
            }),
            Ok(m) => log::warn!("pet pack {} exists twice", m.id),
            Err(e) => log::warn!("a pet pack can't be used: {}", e.text()),
        }
    }
    out
}

/// Checks a file completely, pictures included, and keeps a copy named after its id. The same id
/// replaces the pack from before.
pub fn install(from: &Path, dir: &Path) -> Result<Manifest, Problem> {
    let bytes = read_limited(from)?;
    let files = unzip(&bytes)?;
    let m = manifest(&files)?;
    if ["cats", "poring"].contains(&m.id.as_str()) {
        return Err(Problem::BuiltIn);
    }
    for pet in &m.pets {
        let png = files.get(&pet.sheet).ok_or(Problem::Picture)?;
        check_sheet(&m, png)?;
        decode(png)?;
    }
    let file = dir.join(format!("{}.{EXTENSION}", m.id));
    let count = std::fs::read_dir(dir).map_or(0, |d| d.flatten().count());
    if !file.exists() && count >= MAX_PACKS {
        return Err(Problem::TooMany);
    }
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = file.with_extension("tmp");
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, &file)
    };
    write().map_err(|_| Problem::Disk)?;
    Ok(m)
}

/// Deletes an added pack. Only files of the packs' folder can go.
pub fn remove(pack: &Pack, dir: &Path) -> Result<(), Problem> {
    match &pack.origin {
        Origin::File(path) if path.parent() == Some(dir) => {
            std::fs::remove_file(path).map_err(|_| Problem::Disk)
        }
        _ => Err(Problem::BuiltIn),
    }
}

/// One frame on the texture: what of it isn't empty, and where that belongs in its cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub at: [u32; 2],
    pub size: [u32; 2],
    pub offset: [u32; 2],
}

/// The frames of one pet, every different one once and without empty space around it. That is
/// about a tenth of the sheet.
#[derive(Clone, Debug)]
pub struct Atlas {
    pub image: ColorImage,
    frames: HashMap<[u16; 2], Frame>,
}

impl Atlas {
    /// For a pack that broke while GStream was running.
    pub fn nothing() -> Self {
        Self {
            image: ColorImage::filled([1, 1], Color32::TRANSPARENT),
            frames: HashMap::new(),
        }
    }

    pub fn frame(&self, cell: [u16; 2]) -> Frame {
        self.frames.get(&cell).copied().unwrap_or_default()
    }

    /// Frees the pixels once they are on the graphics card.
    pub fn take_image(&mut self) -> ColorImage {
        std::mem::take(&mut self.image)
    }
}

/// Decodes the pictures of one pet. Takes some milliseconds, so not for the UI thread.
pub fn atlas(pack: &Pack, pet: &str) -> Result<Atlas, Problem> {
    let m = &pack.manifest;
    let sheet = &m.pet(pet).ok_or(Problem::Picture)?.sheet;
    let files = pack.origin.files()?;
    let png = files.get(sheet).ok_or(Problem::Picture)?;
    // Again, as the file may have changed since it was added.
    check_sheet(m, png)?;
    Ok(arrange(m, &decode(png)?))
}

fn arrange(m: &Manifest, sheet: &image::RgbaImage) -> Atlas {
    /// Keeps neighbours from bleeding in when the picture is turned.
    const GAP: u32 = 1;
    let [cw, ch] = m.cell;
    let width = 512.max(cw + 2 * GAP);
    let mut frames: HashMap<[u16; 2], Frame> = HashMap::new();
    let mut known: HashMap<([u32; 2], Vec<u8>), [u32; 2]> = HashMap::new();
    let (mut x, mut y, mut row) = (GAP, GAP, 0);
    for cell in m.animations.iter().flat_map(|a| &a.cells) {
        if frames.contains_key(cell) {
            continue;
        }
        let from = [u32::from(cell[0]) * cw, u32::from(cell[1]) * ch];
        let solid = |x: u32, y: u32| sheet.get_pixel(from[0] + x, from[1] + y)[3] > 0;
        let (mut min, mut max) = ([cw, ch], [0, 0]);
        for py in 0..ch {
            for px in (0..cw).filter(|px| solid(*px, py)) {
                min = [min[0].min(px), min[1].min(py)];
                max = [max[0].max(px + 1), max[1].max(py + 1)];
            }
        }
        if max == [0, 0] {
            frames.insert(*cell, Frame::default());
            continue;
        }
        let size = [max[0] - min[0], max[1] - min[1]];
        let origin = [from[0] + min[0], from[1] + min[1]];
        let pixels: Vec<u8> = (0..size[1])
            .flat_map(|py| (0..size[0]).map(move |px| (px, py)))
            .flat_map(|(px, py)| sheet.get_pixel(origin[0] + px, origin[1] + py).0)
            .collect();
        let at = *known.entry((size, pixels)).or_insert_with(|| {
            if x + size[0] + GAP > width {
                (x, y, row) = (GAP, y + row + GAP, 0);
            }
            let at = [x, y];
            x += size[0] + GAP;
            row = row.max(size[1]);
            at
        });
        let offset = min;
        frames.insert(*cell, Frame { at, size, offset });
    }
    let height = y + row + GAP;
    let mut out = vec![Color32::TRANSPARENT; (width * height) as usize];
    for ((size, pixels), at) in &known {
        for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (px, py) = (i as u32 % size[0], i as u32 / size[0]);
            out[((at[1] + py) * width + at[0] + px) as usize] =
                Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]);
        }
    }
    let image = ColorImage::new([width as usize, height as usize], out);
    Atlas { image, frames }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba([9, 9, 9, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn good() -> Manifest {
        Manifest {
            format: 1,
            id: "test".into(),
            name: "Test".into(),
            cell: [8, 8],
            body: [0.0, 0.0, 8.0, 8.0],
            center: 4.0,
            pets: vec![Pet {
                id: "a".into(),
                name: "A".into(),
                sheet: "a.png".into(),
            }],
            animations: vec![Animation {
                id: "sit".into(),
                cells: vec![[0, 0], [1, 0]],
                ground: 8.0,
                roles: vec!["rest".into(), "from-the-future".into()],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// Installs a pack made of these files into a folder of its own.
    fn try_out(files: &[(&str, &[u8])]) -> Result<Manifest, Problem> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("gstream-pets-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("in.zip");
        std::fs::write(&file, zipped(files)).unwrap();
        let dir = base.join("pets");
        let out = install(&file, &dir);
        let kept = all(&dir).iter().any(|p| !p.origin.built_in());
        assert_eq!(out.is_ok(), kept);
        if let Some(p) = all(&dir).iter().find(|p| !p.origin.built_in()) {
            assert!(atlas(p, "a").is_ok());
            remove(p, &dir).unwrap();
            assert!(all(&dir).iter().all(|p| p.origin.built_in()));
        }
        // Nothing may have landed beside the folder.
        let names: Vec<_> = std::fs::read_dir(&base).unwrap().flatten().collect();
        assert!(names.len() <= 2, "{names:?}");
        std::fs::remove_dir_all(&base).unwrap();
        out
    }

    fn json(m: &Manifest) -> Vec<u8> {
        serde_json::to_vec(m).unwrap()
    }

    #[test]
    fn a_good_pack_goes_in_and_out() {
        let sheet = png(16, 8);
        let m = json(&good());
        assert!(try_out(&[(MANIFEST, &m), ("a.png", &sheet)]).is_ok());
    }

    #[test]
    fn archives_with_anything_odd_are_refused() {
        let (m, sheet) = (json(&good()), png(16, 8));
        for name in [
            "../a.png",
            "..\\a.png",
            "/a.png",
            "C:\\a.png",
            "x/a.png",
            "a.exe",
            "a.png:stream",
            "con.png",
            "lpt1.png",
            "A.PNG",
        ] {
            let files: [(&str, &[u8]); 3] = [(MANIFEST, &m), ("a.png", &sheet), (name, b"x")];
            assert_eq!(try_out(&files), Err(Problem::Name), "{name}");
        }
        assert_eq!(try_out(&[("a.png", &sheet)]), Err(Problem::NotAPack));
        assert_eq!(try_out(&[(MANIFEST, &m)]), Err(Problem::Picture));
        assert_eq!(unzip(b"no archive"), Err(Problem::NotAPack));
        // A few kilobytes that would become many megabytes.
        let bomb = vec![0; MAX_UNPACKED as usize + 1];
        assert_eq!(
            try_out(&[(MANIFEST, &m), ("a.png", &bomb)]),
            Err(Problem::TooLarge)
        );
        let long = vec![b' '; MAX_MANIFEST as usize + 1];
        assert_eq!(try_out(&[(MANIFEST, &long)]), Err(Problem::TooLarge));
        assert_eq!(
            try_out(&[(MANIFEST, &m), ("a.png", b"no picture")]),
            Err(Problem::Picture)
        );
        // Smaller than the cells it is said to have.
        assert_eq!(
            try_out(&[(MANIFEST, &m), ("a.png", &png(8, 8))]),
            Err(Problem::Picture)
        );
    }

    #[test]
    fn descriptions_are_checked() {
        type Change = fn(&mut Manifest);
        let sheet = png(16, 8);
        let bad: [(Change, Problem); 14] = [
            (|m| m.format = 2, Problem::Newer),
            (|m| m.format = 0, Problem::Manifest),
            (|m| m.id = "../up".into(), Problem::Manifest),
            (|m| m.id = "cats".into(), Problem::BuiltIn),
            (|m| m.name = "x".repeat(99), Problem::Manifest),
            (|m| m.cell = [0, 8], Problem::Manifest),
            (|m| m.cell = [9999, 8], Problem::Manifest),
            (|m| m.body = [f32::NAN; 4], Problem::Manifest),
            (|m| m.pets.clear(), Problem::Manifest),
            (|m| m.pets[0].sheet = "../a.png".into(), Problem::Manifest),
            (|m| m.animations[0].fps = 0.0, Problem::Manifest),
            (|m| m.animations[0].cells.clear(), Problem::Manifest),
            (|m| m.animations[0].roles.clear(), Problem::Manifest),
            (
                |m| m.animations[0].cells = vec![[65535, 65535]],
                Problem::Picture,
            ),
        ];
        for (n, (change, problem)) in bad.into_iter().enumerate() {
            let mut m = good();
            change(&mut m);
            let got = try_out(&[(MANIFEST, &json(&m)), ("a.png", &sheet)]);
            assert_eq!(got, Err(problem), "{n}");
        }
    }

    #[test]
    fn frames_follow_the_clock() {
        let mut a = good().animations.remove(0);
        (a.fps, a.rounds) = (4.0, 2);
        assert_eq!(a.seconds(), 1.0);
        assert_eq!(a.at(0.0, false).0, 0);
        assert_eq!(a.at(0.26, false).0, 1);
        assert_eq!(a.at(0.51, false).0, 0);
        assert!((a.at(0.3, false).1.unwrap() - 0.2).abs() < 1e-3);
        // It ends on its last frame and asks for nothing more.
        assert_eq!(a.at(0.8, false), (1, None));
        assert_eq!(a.at(99.0, false), (1, None));
        assert!(a.at(99.0, true).1.is_some());
        a.repeat = true;
        assert!(a.at(99.0, false).1.is_some());
        a.cells.truncate(1);
        assert_eq!(a.at(3.0, false), (0, None));
    }

    #[test]
    fn built_in_packs_are_whole() {
        let packs = all(Path::new("does-not-exist"));
        assert_eq!(packs.len(), if CATS.is_some() { 2 } else { 1 });
        for p in &packs {
            let m = &p.manifest;
            assert!(!m.author.is_empty() && !m.license.is_empty() && !m.source.is_empty());
            for a in &m.animations {
                for r in &a.roles {
                    assert!(Role::ALL.iter().any(|(n, _)| n == r), "{r}");
                }
            }
            for pet in &m.pets {
                let files = p.origin.files().unwrap();
                let sheet = decode(&files[&pet.sheet]).unwrap();
                let atlas = atlas(p, &pet.id).unwrap();
                let [w, h] = atlas.image.resolution();
                // Much smaller than the sheet, and every frame looks as it was drawn.
                assert!(
                    w * h * 3 < (sheet.width() * sheet.height()) as usize,
                    "{w}x{h}"
                );
                for cell in m.animations.iter().flat_map(|a| &a.cells) {
                    let f = atlas.frame(*cell);
                    assert!(f.size[0] > 0, "{} {cell:?} is empty", pet.id);
                    for y in 0..m.cell[1] {
                        for x in 0..m.cell[0] {
                            let drawn = sheet.get_pixel(
                                u32::from(cell[0]) * m.cell[0] + x,
                                u32::from(cell[1]) * m.cell[1] + y,
                            );
                            let (dx, dy) =
                                (x.wrapping_sub(f.offset[0]), y.wrapping_sub(f.offset[1]));
                            let shown = if dx < f.size[0] && dy < f.size[1] {
                                atlas.image[((f.at[0] + dx) as usize, (f.at[1] + dy) as usize)]
                            } else {
                                Color32::TRANSPARENT
                            };
                            let drawn = Color32::from_rgba_unmultiplied(
                                drawn[0], drawn[1], drawn[2], drawn[3],
                            );
                            assert_eq!(shown, drawn);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn missing_sides_are_mirrored() {
        let packs = all(Path::new("does-not-exist"));
        let poring = &packs.last().unwrap().manifest;
        let walk = poring.of(Role::Walk);
        assert!(!poring.facing(&walk, Side::Right).1);
        assert!(poring.facing(&walk, Side::Left).1);
        if packs.len() == 2 {
            let cats = &packs[0].manifest;
            for role in [Role::Walk, Role::Run, Role::Sleep] {
                let list = cats.of(role);
                for side in [Side::Left, Side::Right] {
                    let (i, mirrored) = cats.facing(&list, side);
                    assert!(!mirrored && cats.animations[i].side == side);
                }
            }
        }
    }
}
