//! The companion: how it looks and what it does next. No drawing and no network here, see
//! `ui::pet`. Everything works without any assistant.

pub mod physics;

use serde::{Deserialize, Serialize};

use crate::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Coat {
    /// The cat that belongs to the theme.
    #[default]
    Theme,
    Tuxedo,
    Snow,
    Ginger,
    Gray,
    Midnight,
    Sakura,
    Calico,
    Siamese,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    /// The animal that belongs to the theme.
    #[default]
    Theme,
    Jelly,
    Cat,
    Bunny,
    Dog,
    Fox,
    Panda,
}

impl Species {
    pub fn of(self, theme: Theme) -> Self {
        match (self, theme) {
            (Self::Theme, Theme::Amoled) => Self::Jelly,
            (Self::Theme, Theme::Nekora) => Self::Cat,
            (Self::Theme, Theme::Biscuit) => Self::Dog,
            (other, _) => other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Personality {
    Calm,
    #[default]
    Curious,
    Playful,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Eyes {
    /// The color of the theme's cat.
    #[default]
    Theme,
    Green,
    Amber,
    Blue,
    Pink,
    Lilac,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accessory {
    /// What the theme's cat wears.
    #[default]
    Theme,
    None,
    Collar,
    Bow,
    Glasses,
    Crown,
    Scarf,
    Flower,
    Headphones,
    PartyHat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PetConfig {
    pub enabled: bool,
    pub name: String,
    #[serde(rename = "animal")]
    pub species: Species,
    /// Where versions before 2.0 kept the animal, with the cat as the default for everybody.
    #[serde(rename = "species", skip_serializing)]
    pub legacy: Option<Species>,
    pub personality: Personality,
    /// The eyes and the face turn towards the pointer.
    pub follow: bool,
    /// It casts a shadow on the ground.
    pub shadow: bool,
    pub coat: Coat,
    pub eyes: Eyes,
    pub accessory: Accessory,
    /// Percent.
    pub size: u32,
    /// Where it sits, as a part of the free space: 0 is left and top, 1 right and bottom.
    pub x: f32,
    pub y: f32,
    pub animate: bool,
    pub wander: bool,
    pub naps: bool,
    pub react: bool,
    pub tips: bool,
    pub during_video: bool,
}

impl Default for PetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            name: "Mochi".into(),
            species: Species::Theme,
            legacy: None,
            personality: Personality::Curious,
            follow: true,
            shadow: true,
            coat: Coat::Theme,
            eyes: Eyes::Theme,
            accessory: Accessory::Theme,
            size: 100,
            // The mini player has the other corner.
            x: 0.01,
            y: 0.99,
            animate: true,
            wander: true,
            naps: true,
            react: true,
            tips: true,
            during_video: false,
        }
    }
}

impl PetConfig {
    /// Repairs what a hand-edited file may contain.
    pub fn repair(&mut self) {
        // Somebody who picked another animal keeps it; the old default follows the theme now.
        if let Some(old) = self.legacy.take()
            && old != Species::Cat
            && self.species == Species::Theme
        {
            self.species = old;
        }
        self.size = self.size.clamp(60, 170);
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
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Rest,
    Blink,
    Tail,
    /// From one `x` to another.
    Walk(f32, f32),
    Sleep,
    /// Was petted.
    Happy,
    Eat,
    Dance,
    Stretch,
    Yawn,
    /// Washes itself.
    Groom,
    Jump,
    /// With a ball.
    Play,
    Wave,
    /// Carried by the scruff.
    Held,
    /// Shaken too much.
    Dizzy,
    /// Turns over once.
    Trick,
}

impl Mood {
    /// How long it lasts once started.
    fn seconds(self) -> f64 {
        match self {
            Self::Blink => 0.18,
            Self::Tail => 1.4,
            Self::Walk(..) => 1.6,
            Self::Jump => 1.0,
            Self::Stretch | Self::Yawn => 1.8,
            Self::Play => 4.0,
            Self::Groom => 2.8,
            Self::Trick => 0.9,
            Self::Dizzy => 3.0,
            _ => 2.0,
        }
    }
}

/// What is going on around it.
#[derive(Clone, Copy, Debug, Default)]
pub struct World {
    pub music: bool,
    /// Animations are wanted and motion isn't reduced.
    pub moving: bool,
}

/// Without attention for this long, it dozes off.
const DROWSY: f64 = 90.0;
/// How far it walks from its place, as a part of the free width.
const ROAM: f32 = 0.08;

#[derive(Debug, Default)]
pub struct Brain {
    pub mood: Mood,
    pub since: f64,
    until: f64,
    next: f64,
    noticed: Option<f64>,
    seed: u32,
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

    fn set(&mut self, mood: Mood, now: f64, seconds: f64) {
        (self.mood, self.since, self.until) = (mood, now, now + seconds);
    }

    /// Something to do while nobody does anything with it.
    fn pick(&mut self, x: f32, cfg: &PetConfig) -> Mood {
        use Mood::{Blink, Groom, Jump, Play, Stretch, Tail, Yawn};
        // Mostly small things; the big ones depend on its character.
        let choices: [Mood; 10] = match cfg.personality {
            Personality::Calm => [
                Blink, Blink, Blink, Blink, Tail, Tail, Yawn, Stretch, Groom, Groom,
            ],
            Personality::Curious => [
                Blink, Blink, Blink, Tail, Tail, Groom, Yawn, Stretch, Jump, Play,
            ],
            Personality::Playful => [
                Blink, Blink, Tail, Jump, Jump, Play, Play, Groom, Stretch, Tail,
            ],
        };
        if cfg.wander && self.random() < 0.12 {
            let step = 0.04 + 0.1 * self.random();
            let to = if (self.random() < 0.5 && x > step) || x > 1.0 - step {
                x - step
            } else {
                x + step
            };
            // Never far from where it was put.
            let to = to.clamp((cfg.x - ROAM).max(0.0), (cfg.x + ROAM).min(1.0));
            return Mood::Walk(x, to);
        }
        choices[(self.random() * 10.0) as usize % 10]
    }

    /// Somebody did something with it.
    pub fn touch(&mut self, mood: Mood, now: f64) {
        self.noticed = Some(now);
        self.set(mood, now, mood.seconds());
    }

    /// How far into the current mood, 0 to 1.
    pub fn progress(&self, now: f64) -> f32 {
        let all = (self.until - self.since).max(0.001);
        ((now - self.since) / all).clamp(0.0, 1.0) as f32
    }

    /// Moves on to `now`. Returns in how many seconds the next frame is needed, 0 for right away.
    pub fn tick(&mut self, now: f64, x: f32, world: World, cfg: &PetConfig) -> Option<f64> {
        let noticed = *self.noticed.get_or_insert(now);
        let dancing = world.music && cfg.react;
        if self.mood == Mood::Held {
            return Some(0.0);
        }
        if now >= self.until && !matches!(self.mood, Mood::Rest | Mood::Sleep | Mood::Dance) {
            self.set(Mood::Rest, now, 0.0);
            let pause = match cfg.personality {
                Personality::Calm => 9.0,
                Personality::Curious => 5.0,
                Personality::Playful => 2.5,
            };
            self.next = now + pause * (1.0 + 1.4 * f64::from(self.random()));
        }
        match self.mood {
            Mood::Rest | Mood::Sleep | Mood::Dance if dancing => {
                if self.mood != Mood::Dance {
                    self.set(Mood::Dance, now, 0.0);
                }
            }
            Mood::Dance => self.set(Mood::Rest, now, 0.0),
            Mood::Rest if cfg.naps && now - noticed > DROWSY => self.set(Mood::Sleep, now, 0.0),
            Mood::Rest if world.moving && now >= self.next => {
                let mood = self.pick(x, cfg);
                self.set(mood, now, mood.seconds());
            }
            _ => {}
        }
        if !world.moving {
            // Only the end of a reaction changes the picture.
            return match self.mood {
                Mood::Rest if cfg.naps => Some((noticed + DROWSY - now).max(1.0)),
                Mood::Rest | Mood::Sleep | Mood::Dance => None,
                _ => Some((self.until - now).max(0.05)),
            };
        }
        Some(match self.mood {
            Mood::Rest => (self.next - now).max(0.05),
            // Asleep it lies still until somebody wakes it.
            Mood::Sleep => return None,
            Mood::Dance => 0.08,
            _ => 0.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: World = World {
        music: false,
        moving: false,
    };
    const MOVING: World = World {
        music: false,
        moving: true,
    };

    #[test]
    fn petting_passes_and_then_it_naps() {
        let cfg = PetConfig::default();
        let mut b = Brain::default();
        b.tick(0.0, 0.5, STILL, &cfg);
        b.touch(Mood::Happy, 1.0);
        b.tick(2.0, 0.5, STILL, &cfg);
        assert_eq!(b.mood, Mood::Happy);
        b.tick(3.1, 0.5, STILL, &cfg);
        assert_eq!(b.mood, Mood::Rest);
        b.tick(200.0, 0.5, STILL, &cfg);
        assert_eq!(b.mood, Mood::Sleep);
    }

    #[test]
    fn reduced_motion_never_walks_and_asks_for_no_frames() {
        let cfg = PetConfig {
            naps: false,
            ..Default::default()
        };
        let mut b = Brain::default();
        for i in 0..500 {
            assert_eq!(b.tick(f64::from(i), 0.5, STILL, &cfg), None);
            assert_eq!(b.mood, Mood::Rest);
        }
    }

    #[test]
    fn walks_stay_on_screen_and_idle_frames_are_rare() {
        let cfg = PetConfig::default();
        let mut b = Brain::default();
        let (mut now, mut x, mut walked) = (0.0, cfg.x, false);
        for _ in 0..8000 {
            let wait = b.tick(now, x, MOVING, &cfg).unwrap();
            if let Mood::Walk(_, to) = b.mood {
                assert!((to - cfg.x).abs() <= ROAM + 0.001 && (0.0..=1.0).contains(&to));
                (x, walked) = (to, true);
            }
            now += wait.max(0.03);
            b.noticed = Some(now);
        }
        assert!(walked);
    }

    #[test]
    fn dances_to_music_only_if_allowed() {
        let mut cfg = PetConfig::default();
        let mut b = Brain::default();
        let loud = World {
            music: true,
            moving: true,
        };
        b.tick(0.0, 0.5, loud, &cfg);
        assert_eq!(b.mood, Mood::Dance);
        cfg.react = false;
        b.tick(1.0, 0.5, loud, &cfg);
        assert_eq!(b.mood, Mood::Rest);
    }

    #[test]
    fn every_character_gets_up_to_something() {
        for personality in [
            Personality::Calm,
            Personality::Curious,
            Personality::Playful,
        ] {
            let cfg = PetConfig {
                personality,
                naps: false,
                ..Default::default()
            };
            let mut b = Brain::default();
            let (mut now, mut seen) = (0.0, Vec::new());
            for _ in 0..4000 {
                let wait = b.tick(now, cfg.x, MOVING, &cfg).unwrap();
                if !seen.contains(&std::mem::discriminant(&b.mood)) {
                    seen.push(std::mem::discriminant(&b.mood));
                }
                now += wait.max(0.05);
            }
            assert!(seen.len() >= 6, "{personality:?}: {}", seen.len());
        }
    }

    #[test]
    fn the_old_default_follows_the_theme_and_a_choice_stays() {
        for (saved, expected) in [("Cat", Species::Theme), ("Fox", Species::Fox)] {
            let mut c: PetConfig =
                serde_json::from_str(&format!(r#"{{"species":"{saved}"}}"#)).unwrap();
            c.repair();
            assert_eq!(c.species, expected);
            let written = serde_json::to_string(&c).unwrap();
            assert!(written.contains("\"animal\"") && !written.contains("\"species\""));
        }
        assert_eq!(Species::Theme.of(Theme::Amoled), Species::Jelly);
    }

    #[test]
    fn repairs_odd_files() {
        let mut c = PetConfig {
            size: 9999,
            x: f32::NAN,
            y: -3.0,
            name: "x".repeat(99),
            ..Default::default()
        };
        c.repair();
        assert_eq!((c.size, c.x, c.y, c.name.len()), (170, 1.0, 0.0, 24));
    }
}
