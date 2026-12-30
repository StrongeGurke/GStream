//! The companion: which one it is and what it does next. No drawing and no network here, see
//! `ui::pet`. Its looks come from pet packs, see `pet::pack`. Everything works without any
//! assistant.

pub mod gaze;
pub mod pack;
pub mod physics;

use std::collections::{BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::theme::Theme;
use pack::{Manifest, Pack, Role, Side};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Personality {
    Calm,
    #[default]
    Curious,
    Playful,
}

/// A pet of a pack.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub pack: String,
    pub pet: String,
}

impl Choice {
    pub fn new(pack: &str, pet: &str) -> Self {
        Self {
            pack: pack.into(),
            pet: pet.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PetConfig {
    pub enabled: bool,
    pub name: String,
    /// `None` is the one that belongs to the theme.
    pub choice: Option<Choice>,
    pub personality: Personality,
    /// It glances at the pointer when that is close.
    pub follow: bool,
    /// It casts a shadow on the ground.
    pub shadow: bool,
    /// Percent.
    pub size: u32,
    /// Percent of the speed the animations were drawn for.
    pub speed: u32,
    /// Where it sits, as a part of the free space: 0 is left and top, 1 right and bottom.
    pub x: f32,
    pub y: f32,
    pub animate: bool,
    pub wander: bool,
    /// Walks across the whole window instead of staying near its place.
    pub far: bool,
    pub naps: bool,
    pub react: bool,
    /// Hearts, stars and notes around it.
    pub effects: bool,
    /// Poring comes along to play.
    pub friend: bool,
    pub tips: bool,
    pub during_video: bool,
    /// Animations it doesn't do on its own, as `pack/animation`.
    pub muted: BTreeSet<String>,

    // What versions before 3.0 drew. Read once to find the closest pet, never written.
    #[serde(rename = "animal", skip_serializing)]
    pub animal: Option<String>,
    #[serde(skip_serializing)]
    pub species: Option<String>,
    #[serde(skip_serializing)]
    pub coat: Option<String>,
}

impl Default for PetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            name: "Mochi".into(),
            choice: None,
            personality: Personality::Curious,
            follow: true,
            shadow: true,
            size: 100,
            speed: 100,
            // The mini player has the other corner.
            x: 0.01,
            y: 1.0,
            animate: true,
            wander: true,
            far: false,
            naps: true,
            react: true,
            effects: true,
            friend: true,
            tips: true,
            during_video: false,
            muted: BTreeSet::new(),
            animal: None,
            species: None,
            coat: None,
        }
    }
}

impl PetConfig {
    /// Repairs what a hand-edited file may contain, and takes over older choices.
    pub fn repair(&mut self) {
        // Before 2.0 the animal was called `species`, with the cat as everybody's default.
        let animal = self.animal.take();
        let before = self.species.take().filter(|s| s != "Cat");
        let animal = animal.filter(|a| a != "Theme").or(before);
        let coat = self.coat.take().filter(|c| c != "Theme");
        if self.choice.is_none() {
            self.choice = match (animal.as_deref(), coat.as_deref()) {
                (Some("Jelly"), _) => Some(Choice::new("poring", "poring")),
                (_, Some("Ginger")) => Some(Choice::new("cats", "ginger")),
                (_, Some("Snow" | "Sakura" | "Calico" | "Siamese")) => {
                    Some(Choice::new("cats", "white"))
                }
                (_, Some(_)) => Some(Choice::new("cats", "black")),
                _ => None,
            };
        }
        self.size = self.size.clamp(50, 300);
        self.speed = self.speed.clamp(50, 200);
        for v in [&mut self.x, &mut self.y] {
            *v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
        if self.name.chars().count() > 24 {
            self.name = self.name.chars().take(24).collect();
        }
        while self.muted.len() > 400 {
            self.muted.pop_last();
        }
    }

    /// The pet to show. A pack that is gone makes way for the theme's pet, without forgetting the
    /// choice.
    pub fn find<'a>(&self, packs: &'a [Pack], theme: Theme) -> Option<(&'a Pack, String)> {
        let ours = match theme {
            Theme::Amoled => Choice::new("cats", "black"),
            Theme::Nekora => Choice::new("cats", "white"),
            Theme::Biscuit => Choice::new("cats", "ginger"),
        };
        [self.choice.as_ref(), Some(&ours)]
            .into_iter()
            .flatten()
            .find_map(|c| {
                let pack = packs.iter().find(|p| p.manifest.id == c.pack)?;
                pack.manifest.pet(&c.pet)?;
                Some((pack, c.pet.clone()))
            })
            .or_else(|| {
                let first = packs.first()?;
                Some((first, first.manifest.pets.first()?.id.clone()))
            })
    }

    pub fn allows(&self, m: &Manifest, animation: usize) -> bool {
        !self.muted.contains(&key(m, animation))
    }

    pub fn allow(&mut self, m: &Manifest, animation: usize, on: bool) {
        let key = key(m, animation);
        if on {
            self.muted.remove(&key);
        } else {
            self.muted.insert(key);
        }
    }
}

fn key(m: &Manifest, animation: usize) -> String {
    format!("{}/{}", m.id, m.animations[animation].id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Rest,
    /// Something small on its own.
    Idle,
    /// From one `x` to another.
    Walk(f32, f32),
    Sleep,
    /// Was petted.
    Happy,
    Eat,
    Dance,
    /// Before it falls asleep.
    Yawn,
    Play,
    Wave,
    /// Has something to say, or something is ready.
    Talk,
    Greet,
    /// Carried by the scruff.
    Held,
    /// Shaken too much.
    Dizzy,
    Trick,
}

impl Mood {
    fn role(self) -> Role {
        match self {
            Self::Rest => Role::Rest,
            Self::Idle => Role::Idle,
            Self::Walk(..) => Role::Walk,
            Self::Sleep => Role::Sleep,
            Self::Happy => Role::Happy,
            Self::Eat => Role::Eat,
            Self::Dance => Role::Dance,
            Self::Yawn => Role::Yawn,
            Self::Play => Role::Play,
            Self::Wave => Role::Wave,
            Self::Talk => Role::Talk,
            Self::Greet => Role::Greet,
            Self::Held => Role::Held,
            Self::Dizzy => Role::Dizzy,
            Self::Trick => Role::Trick,
        }
    }

    /// At least this long, however short its animation is.
    pub fn least(self) -> f64 {
        match self {
            Self::Happy | Self::Dizzy => 1.6,
            Self::Play => 4.0,
            Self::Eat | Self::Trick => 1.2,
            _ => 0.0,
        }
    }

    /// Stays until something else happens.
    fn stays(self) -> bool {
        matches!(self, Self::Rest | Self::Sleep | Self::Dance | Self::Held)
    }
}

/// What is going on around it.
#[derive(Clone, Copy, Debug, Default)]
pub struct World {
    pub music: bool,
    /// Animations are wanted and motion isn't reduced.
    pub moving: bool,
    /// Width it can walk over, in pixels of its pictures.
    pub room: f32,
    /// Where it would like to look.
    pub look: Side,
    /// Where there is room for a friend to play with.
    pub company: Side,
}

/// One animation of a sequence.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clip {
    pub animation: usize,
    pub mirrored: bool,
    /// Infinite for what stays.
    seconds: f64,
}

/// Without attention for this long, it dozes off.
const DROWSY: f64 = 90.0;
/// Breathing out and in while it rests. Without it, resting would be a single picture that stands
/// still for many seconds, which looks as if the app hung.
const BREATH: (f64, f64) = (1.05, 0.8);
/// How far it walks from its place, as a part of the free width.
const ROAM: f32 = 0.08;
/// Further than this it runs.
const FAR: f32 = 0.3;

#[derive(Debug, Default)]
pub struct Brain {
    pub mood: Mood,
    clip: Clip,
    /// Start of the clip.
    since: f64,
    /// Clips that lead to the mood's own, and that one.
    then: VecDeque<Clip>,
    /// Start of the mood's own clip, which a walk is measured from.
    begun: f64,
    next: f64,
    noticed: Option<f64>,
    seed: u32,
    yawned: bool,
    ready: bool,
    /// The side it was last asked to look to. A pack may have no pictures for it.
    looked: Side,
}

impl Brain {
    fn random(&mut self) -> f32 {
        // Good enough to not look like a clock.
        let mut s = self.seed.wrapping_add(0x9e37_79b9);
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.seed = s;
        (s % 1000) as f32 / 1000.0
    }

    fn any(&mut self, of: &[usize]) -> usize {
        of[(self.random() * of.len() as f32) as usize % of.len()]
    }

    /// Changes to a mood by way of the poses in between.
    fn start(&mut self, mood: Mood, now: f64, m: &Manifest, world: World) {
        let pose = m.animations[self.clip.animation].pose.clone();
        let list = m.of(mood.role());
        let same: Vec<usize> = list
            .iter()
            .copied()
            .filter(|i| m.animations[*i].pose == pose)
            .collect();
        let (animation, mirrored) = match mood {
            Mood::Walk(from, to) => {
                let side = if to < from { Side::Left } else { Side::Right };
                let run = (to - from).abs() > FAR;
                m.facing(&m.of(if run { Role::Run } else { Role::Walk }), side)
            }
            Mood::Play => {
                let near: Vec<usize> = (list.iter().copied())
                    .filter(|i| m.animations[*i].side == world.company)
                    .collect();
                if near.is_empty() {
                    m.facing(&list, world.company)
                } else {
                    (self.any(&near), false)
                }
            }
            // Stays as it is: sitting, standing or lying.
            Mood::Rest => m.facing(if same.is_empty() { &list } else { &same }, world.look),
            Mood::Talk | Mood::Dance | Mood::Happy if !same.is_empty() => (self.any(&same), false),
            _ => (self.any(&list), false),
        };
        self.play(mood, animation, mirrored, now, m, world);
    }

    fn play(
        &mut self,
        mood: Mood,
        animation: usize,
        mirrored: bool,
        now: f64,
        m: &Manifest,
        world: World,
    ) {
        let (from, to) = (&m.animations[self.clip.animation], &m.animations[animation]);
        let seconds = match mood {
            Mood::Walk(a, b) => {
                let speed = f64::from((to.stride * to.fps).max(1.0));
                (f64::from((a - b).abs() * world.room) / speed).clamp(0.2, 20.0)
            }
            _ if mood.stays() => f64::INFINITY,
            _ => to.seconds().max(mood.least()),
        };
        self.then.clear();
        // Nobody drops flat on the floor or jumps up from it, except in somebody's hand.
        let lies = |pose: &str| pose == "lie";
        let sudden = mood == Mood::Held || self.mood == Mood::Held || !self.ready;
        if lies(&from.pose) != lies(&to.pose) && !sudden && world.moving {
            let low = if lies(&to.pose) { to.side } else { from.side };
            let settle: Vec<usize> = (0..m.animations.len())
                .filter(|i| m.animations[*i].is(Role::Settle))
                .collect();
            if !settle.is_empty() {
                let (animation, mirrored) = m.facing(&settle, low);
                self.then.push_back(Clip {
                    animation,
                    mirrored,
                    seconds: m.animations[animation].seconds().max(0.2),
                });
            }
        }
        self.then.push_back(Clip {
            animation,
            mirrored,
            seconds,
        });
        self.mood = mood;
        self.ready = true;
        self.looked = world.look;
        self.advance(now);
    }

    fn advance(&mut self, now: f64) {
        if let Some(clip) = self.then.pop_front() {
            (self.clip, self.since) = (clip, now);
            if self.then.is_empty() {
                self.begun = now;
            }
        }
    }

    /// Something to do while nobody does anything with it.
    fn pick(&mut self, x: f32, now: f64, m: &Manifest, world: World, cfg: &PetConfig) {
        if cfg.wander && self.random() < if cfg.far { 0.3 } else { 0.15 } {
            let (low, high) = if cfg.far {
                (0.0, 1.0)
            } else {
                // Never far from where it was put.
                ((cfg.x - ROAM).max(0.0), (cfg.x + ROAM).min(1.0))
            };
            let to = low + (high - low) * self.random();
            if (to - x).abs() * world.room > 24.0 {
                return self.start(Mood::Walk(x, to), now, m, world);
            }
        }
        let weight = |i: usize| match (m.animations[i].lively, cfg.personality) {
            (true, Personality::Calm) => 0.15,
            (true, Personality::Playful) => 2.5,
            _ => 1.0,
        };
        let list: Vec<(usize, f32)> = m
            .of(Role::Idle)
            .into_iter()
            .filter(|i| cfg.allows(m, *i))
            .map(|i| (i, weight(i)))
            .collect();
        let mut left = self.random() * list.iter().map(|(_, w)| w).sum::<f32>();
        let chosen = list.iter().find(|(_, w)| {
            left -= w;
            left <= 0.0
        });
        match chosen.or(list.last()) {
            Some((i, _)) => self.play(Mood::Idle, *i, false, now, m, world),
            None => self.pause(now, cfg),
        }
    }

    fn pause(&mut self, now: f64, cfg: &PetConfig) {
        let pause = match cfg.personality {
            Personality::Calm => 7.0,
            Personality::Curious => 3.0,
            Personality::Playful => 1.4,
        };
        self.next = now + pause * (1.0 + 1.4 * f64::from(self.random()));
    }

    /// Somebody did something with it.
    pub fn touch(&mut self, mood: Mood, now: f64, m: &Manifest, world: World) {
        self.noticed = Some(now);
        self.start(mood, now, m, world);
    }

    /// Back to doing nothing, for example after it was put down.
    pub fn settle(&mut self, now: f64, m: &Manifest, world: World, cfg: &PetConfig) {
        self.touch(Mood::Rest, now, m, world);
        self.pause(now, cfg);
    }

    /// Seconds in the current mood, without the way there.
    pub fn time(&self, now: f64) -> f64 {
        if self.then.is_empty() {
            now - self.begun
        } else {
            0.0
        }
    }

    /// Where a walk has it right now.
    pub fn place(&self, now: f64) -> Option<f32> {
        let Mood::Walk(from, to) = self.mood else {
            return None;
        };
        // Steadily, or the feet would slide.
        let k = (self.time(now) / self.clip.seconds).clamp(0.0, 1.0) as f32;
        Some(from + (to - from) * if self.then.is_empty() { k } else { 0.0 })
    }

    /// The clip and the number of its frame.
    pub fn frame(&self, now: f64, m: &Manifest, moving: bool) -> (Clip, usize) {
        let a = &m.animations[self.clip.animation];
        let t = if moving {
            now - self.since
        } else {
            // Without motion, a picture from the middle says what it is.
            a.round() / 2.0
        };
        (self.clip, a.at(t, true).0)
    }

    /// Whether its body is down between two breaths, and in how many seconds that changes. Only
    /// while it rests: everything else moves by itself.
    pub fn breath(&self, now: f64) -> (bool, f64) {
        if self.mood != Mood::Rest || !self.then.is_empty() {
            return (false, f64::INFINITY);
        }
        let t = (now - self.begun).max(0.0) % (BREATH.0 + BREATH.1);
        if t < BREATH.0 {
            (false, BREATH.0 - t)
        } else {
            (true, BREATH.0 + BREATH.1 - t)
        }
    }

    /// Moves on to `now`. Returns in how many seconds the next frame is needed: 0 is the next one
    /// the screen can show, `None` for as long as nothing happens to it.
    pub fn tick(
        &mut self,
        now: f64,
        x: f32,
        world: World,
        m: &Manifest,
        cfg: &PetConfig,
    ) -> Option<f64> {
        let noticed = *self.noticed.get_or_insert(now);
        if !self.ready {
            self.start(Mood::Rest, now, m, world);
            self.pause(now, cfg);
        }
        let end = self.since + self.clip.seconds;
        if now >= end {
            // A frame is always a little late. That mustn't add up from clip to clip.
            let end = if now - end < 0.1 { end } else { now };
            if self.then.is_empty() {
                self.start(Mood::Rest, end, m, world);
                self.pause(now, cfg);
            } else {
                self.advance(end);
            }
        }
        let dancing = world.music && cfg.react;
        match self.mood {
            Mood::Rest | Mood::Sleep if dancing => self.start(Mood::Dance, now, m, world),
            Mood::Dance if !dancing => {
                self.start(Mood::Rest, now, m, world);
                self.pause(now, cfg);
            }
            Mood::Rest if cfg.naps && now - noticed > DROWSY => {
                let mood = if world.moving && !self.yawned {
                    Mood::Yawn
                } else {
                    Mood::Sleep
                };
                self.yawned = mood == Mood::Yawn;
                self.start(mood, now, m, world);
            }
            Mood::Rest if world.moving && now >= self.next => self.pick(x, now, m, world, cfg),
            Mood::Rest if self.looked != world.look => {
                self.start(Mood::Rest, now, m, world);
            }
            _ => {}
        }
        if !world.moving {
            // Only the end of a reaction changes the picture.
            return match self.mood {
                Mood::Rest if cfg.naps => Some((noticed + DROWSY - now).max(1.0)),
                Mood::Rest | Mood::Sleep | Mood::Dance | Mood::Held => None,
                _ => Some((self.since + self.clip.seconds - now).max(0.05)),
            };
        }
        let a = &m.animations[self.clip.animation];
        let frame = a.at(now - self.since, true).1;
        let end = self.since + self.clip.seconds - now;
        let until = match self.mood {
            Mood::Rest => (self.next - now).min(self.breath(now).1).max(0.02),
            // It moves on between two steps, as smoothly as the screen can show it. Anything
            // slower only looks right while something else, like the pointer, causes frames.
            Mood::Walk(..) if self.then.is_empty() => return Some(0.0),
            _ => end.max(0.02),
        };
        let wait = frame.map_or(until, |f| f.min(until));
        wait.is_finite().then_some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: World = World {
        music: false,
        moving: false,
        room: 500.0,
        look: Side::Front,
        company: Side::Right,
    };
    const MOVING: World = World {
        moving: true,
        ..STILL
    };

    fn packs() -> Vec<Pack> {
        pack::all(std::path::Path::new("does-not-exist"))
    }

    /// Runs the same check with every built-in pack.
    fn each(check: impl Fn(&Manifest)) {
        for p in packs() {
            check(&p.manifest);
        }
    }

    #[test]
    fn petting_passes_and_then_it_naps() {
        each(|m| {
            let cfg = PetConfig::default();
            let mut b = Brain::default();
            b.tick(0.0, 0.5, STILL, m, &cfg);
            b.touch(Mood::Happy, 1.0, m, STILL);
            b.tick(1.5, 0.5, STILL, m, &cfg);
            assert_eq!(b.mood, Mood::Happy);
            b.tick(9.0, 0.5, STILL, m, &cfg);
            assert_eq!(b.mood, Mood::Rest);
            b.tick(200.0, 0.5, STILL, m, &cfg);
            assert_eq!(b.mood, Mood::Sleep);
        });
    }

    #[test]
    fn reduced_motion_never_walks_and_asks_for_no_frames() {
        each(|m| {
            let cfg = PetConfig {
                naps: false,
                ..Default::default()
            };
            let mut b = Brain::default();
            for i in 0..500 {
                assert_eq!(b.tick(f64::from(i), 0.5, STILL, m, &cfg), None);
                assert_eq!(b.mood, Mood::Rest);
            }
        });
    }

    /// What is on the screen: the clip, its frame, the breath and the place.
    fn picture(b: &Brain, now: f64, m: &Manifest) -> (Clip, usize, bool, Option<f32>) {
        let (clip, frame) = b.frame(now, m, true);
        (clip, frame, b.breath(now).0, b.place(now))
    }

    /// Nobody touches the pointer, and only the frames it asks for itself are drawn.
    #[test]
    fn it_never_looks_frozen_awake_or_asleep() {
        each(|m| {
            for personality in [
                Personality::Calm,
                Personality::Curious,
                Personality::Playful,
            ] {
                let cfg = PetConfig {
                    personality,
                    ..Default::default()
                };
                let mut b = Brain::default();
                let (mut now, mut x, mut frames) = (0.0, cfg.x, 0);
                let (mut last, mut changed) = (None, 0.0);
                let mut slept = false;
                while now < 900.0 {
                    let wait = b.tick(now, x, MOVING, m, &cfg);
                    x = b.place(now).unwrap_or(x);
                    slept |= b.mood == Mood::Sleep;
                    let seen = Some(picture(&b, now, m));
                    if seen != last {
                        // A pack without a second picture for sleeping can't do better.
                        let single = m.animations[b.clip.animation].cells.len() == 1;
                        let still = now - changed;
                        assert!(still < 1.3 || (single && slept), "{:?} {still}", b.mood);
                        (last, changed) = (seen, now);
                    }
                    now += wait.unwrap_or(1.0).max(1.0 / 60.0);
                    frames += 1;
                }
                assert!(slept);
                assert!(frames < 900 * 12, "{frames}");
            }
        });
    }

    #[test]
    fn asleep_it_needs_only_a_frame_per_second() {
        each(|m| {
            let cfg = PetConfig::default();
            let mut b = Brain::default();
            b.tick(0.0, 0.5, MOVING, m, &cfg);
            b.tick(91.0, 0.5, MOVING, m, &cfg);
            assert_eq!(b.mood, Mood::Yawn);
            b.start(Mood::Sleep, 100.0, m, MOVING);
            let (mut now, mut frames) = (102.0, 0);
            while now < 162.0 {
                now += b.tick(now, 0.5, MOVING, m, &cfg).unwrap_or(10.0);
                frames += 1;
            }
            assert!(frames <= 61, "{frames}");
            assert_eq!(b.mood, Mood::Sleep);
            // Somebody wakes it.
            b.touch(Mood::Happy, now, m, MOVING);
            assert!(b.tick(now, 0.5, MOVING, m, &cfg).is_some());
        });
    }

    #[test]
    fn walks_stay_near_and_idle_frames_are_rare() {
        each(|m| {
            for far in [false, true] {
                let cfg = PetConfig {
                    far,
                    naps: false,
                    ..Default::default()
                };
                let mut b = Brain::default();
                let (mut now, mut x, mut walked, mut frames) = (0.0, cfg.x, false, 0);
                while now < 3600.0 {
                    let mut wait = b.tick(now, x, MOVING, m, &cfg).unwrap();
                    if wait == 0.0 {
                        assert!(matches!(b.mood, Mood::Walk(..)));
                        wait = 1.0 / 60.0;
                    }
                    if let Some(at) = b.place(now) {
                        assert!((0.0..=1.0).contains(&at));
                        assert!(far || (at - cfg.x).abs() <= ROAM + 0.001);
                        (x, walked) = (at, true);
                    }
                    now += wait;
                    frames += 1;
                }
                assert!(walked);
                // Nowhere near one per refresh of the screen.
                assert!(frames < 3600 * 18, "{far} {frames}");
            }
        });
    }

    /// The pointer stands still, so nothing but the brain's own requests causes frames.
    #[test]
    fn every_frame_comes_in_time_on_its_own() {
        each(|m| {
            for screen in [60.0, 144.0] {
                let cfg = PetConfig {
                    personality: Personality::Playful,
                    far: true,
                    naps: false,
                    ..Default::default()
                };
                let mut b = Brain::default();
                let (mut now, mut x) = (0.0, 0.5);
                let mut last: Option<(Clip, usize, f64)> = None;
                let mut place: Option<(f32, f64)> = None;
                while now < 600.0 {
                    let wait = b.tick(now, x, MOVING, m, &cfg).unwrap();
                    let (clip, frame) = b.frame(now, m, true);
                    let a = &m.animations[clip.animation];
                    if let Some((c, f, since)) = last {
                        if (c, f) == (clip, frame) {
                            let shown = now - since;
                            let due = 1.0 / f64::from(a.fps);
                            let changes = a.cells.len() > 1;
                            assert!(!changes || shown < due + 1.5 / screen, "{} {shown}", a.id);
                        } else {
                            // None was left out.
                            let n = a.cells.len();
                            assert!(c != clip || frame == (f + 1) % n, "{} {f} {frame}", a.id);
                            last = None;
                        }
                    }
                    last = last.or(Some((clip, frame, now)));
                    // While it gets up for a walk it stays where it is.
                    if let Some(at) = b.place(now).filter(|_| b.then.is_empty()) {
                        if let Some((before, when)) = place {
                            assert!(now - when < 1.5 / screen, "{}", now - when);
                            assert!((at - before).abs() * MOVING.room < 260.0 / screen as f32);
                        }
                        (place, x) = (Some((at, now)), at);
                    } else {
                        place = None;
                    }
                    // The screen shows it at its next refresh.
                    now = ((now + wait.max(1e-4)) * screen).ceil() / screen;
                }
            }
        });
    }

    #[test]
    fn looking_to_a_side_without_pictures_does_not_restart_it() {
        each(|m| {
            for look in [Side::Left, Side::Right, Side::Back, Side::Front] {
                let world = World { look, ..MOVING };
                let mut b = Brain::default();
                let cfg = PetConfig::default();
                b.tick(0.0, 0.5, world, m, &cfg);
                b.tick(0.5, 0.5, world, m, &cfg);
                assert_eq!(b.since, 0.0);
            }
        });
    }

    #[test]
    fn lying_down_and_getting_up_take_a_step() {
        let packs = packs();
        let Some(cats) = packs.iter().find(|p| p.manifest.id == "cats") else {
            return;
        };
        let m = &cats.manifest;
        let cfg = PetConfig::default();
        let mut b = Brain::default();
        b.tick(0.0, 0.5, MOVING, m, &cfg);
        let pose = |b: &Brain| m.animations[b.clip.animation].pose.clone();
        assert_eq!(pose(&b), "sit");
        b.start(Mood::Sleep, 1.0, m, MOVING);
        assert_eq!(pose(&b), "crouch");
        b.tick(1.3, 0.5, MOVING, m, &cfg);
        assert_eq!(pose(&b), "lie");
        b.touch(Mood::Wave, 5.0, m, MOVING);
        assert_eq!(pose(&b), "crouch");
        b.tick(5.3, 0.5, MOVING, m, &cfg);
        assert_eq!(pose(&b), "sit");
        // From the hand it goes at once.
        b.touch(Mood::Held, 6.0, m, MOVING);
        assert!(b.then.is_empty());
    }

    #[test]
    fn dances_to_music_only_if_allowed() {
        each(|m| {
            let mut cfg = PetConfig::default();
            let mut b = Brain::default();
            let loud = World {
                music: true,
                ..MOVING
            };
            b.tick(0.0, 0.5, loud, m, &cfg);
            assert_eq!(b.mood, Mood::Dance);
            cfg.react = false;
            b.tick(1.0, 0.5, loud, m, &cfg);
            assert_eq!(b.mood, Mood::Rest);
        });
    }

    #[test]
    fn muted_animations_stay_away_and_the_others_all_come() {
        let packs = packs();
        let m = &packs[0].manifest;
        let idle = m.of(Role::Idle);
        let mut cfg = PetConfig {
            personality: Personality::Playful,
            naps: false,
            ..Default::default()
        };
        cfg.allow(m, idle[0], false);
        let mut b = Brain::default();
        let (mut now, mut seen) = (0.0, BTreeSet::new());
        for _ in 0..60_000 {
            now += b.tick(now, cfg.x, MOVING, m, &cfg).unwrap().max(0.02);
            if b.mood == Mood::Idle && b.then.is_empty() {
                seen.insert(b.clip.animation);
            }
        }
        assert!(!seen.contains(&idle[0]));
        assert_eq!(seen.len(), idle.len() - 1);
        cfg.allow(m, idle[0], true);
        assert!(cfg.muted.is_empty());
    }

    #[test]
    fn older_choices_become_the_closest_pet() {
        for (saved, expected) in [
            (r#"{"species":"Cat"}"#, None),
            (r#"{"animal":"Theme","coat":"Theme"}"#, None),
            (r#"{"animal":"Fox","coat":"Theme","eyes":"Pink"}"#, None),
            (
                r#"{"animal":"Jelly"}"#,
                Some(Choice::new("poring", "poring")),
            ),
            (
                r#"{"animal":"Cat","coat":"Ginger","accessory":"Crown"}"#,
                Some(Choice::new("cats", "ginger")),
            ),
            (
                r#"{"animal":"Cat","coat":"Siamese"}"#,
                Some(Choice::new("cats", "white")),
            ),
        ] {
            let mut c: PetConfig = serde_json::from_str(saved).unwrap();
            c.repair();
            assert_eq!(c.choice, expected, "{saved}");
            let written = serde_json::to_string(&c).unwrap();
            assert!(!written.contains("animal") && !written.contains("coat"));
        }
    }

    #[test]
    fn a_pack_that_is_gone_leaves_a_pet() {
        let packs = packs();
        let cfg = PetConfig {
            choice: Some(Choice::new("gone", "x")),
            ..Default::default()
        };
        for theme in [Theme::Amoled, Theme::Nekora, Theme::Biscuit] {
            assert!(cfg.find(&packs, theme).is_some());
        }
        assert!(cfg.find(&[], Theme::Amoled).is_none());
    }

    #[test]
    fn repairs_odd_files() {
        let mut c = PetConfig {
            size: 9999,
            speed: 0,
            x: f32::NAN,
            y: -3.0,
            name: "x".repeat(99),
            ..Default::default()
        };
        c.repair();
        assert_eq!((c.size, c.speed, c.x, c.y), (300, 50, 1.0, 0.0));
        assert_eq!(c.name.len(), 24);
    }
}
