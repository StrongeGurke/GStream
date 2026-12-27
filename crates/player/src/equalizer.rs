//! Ten-band equalizer: what the user sets, and how it becomes an FFmpeg filter chain.

/// Center frequencies in Hz, one octave apart.
pub const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Largest boost or cut in dB.
pub const RANGE: f32 = 12.0;

/// Gains in dB.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub on: bool,
    pub preamp: f32,
    pub bands: [f32; 10],
    /// Lowers the volume by the largest boost, so that nothing has to be limited.
    pub headroom: bool,
}

impl Default for Equalizer {
    fn default() -> Self {
        Self {
            on: false,
            preamp: 0.0,
            bands: [0.0; 10],
            headroom: true,
        }
    }
}

impl Equalizer {
    /// Hand-edited or damaged settings must not hurt ears.
    pub fn sane(mut self) -> Self {
        for v in self.bands.iter_mut().chain([&mut self.preamp]) {
            *v = if v.is_finite() {
                v.clamp(-RANGE, RANGE)
            } else {
                0.0
            };
        }
        self
    }

    /// Change in dB at `hz` by all bands together. The same peaking filters FFmpeg uses, at
    /// 48 kHz.
    pub fn response(&self, hz: f32) -> f32 {
        let turn = std::f32::consts::TAU / 48_000.0;
        let (sin, cos) = (turn * hz).sin_cos();
        let (sin2, cos2) = (turn * hz * 2.0).sin_cos();
        let power = |b0: f32, b1: f32, b2: f32| {
            (b0 + b1 * cos + b2 * cos2).powi(2) + (b1 * sin + b2 * sin2).powi(2)
        };
        BANDS
            .iter()
            .zip(self.bands)
            .filter(|(_, gain)| *gain != 0.0)
            .map(|(f, gain)| {
                let a = 10_f32.powf(gain / 40.0);
                let w = turn * f;
                let alpha = w.sin() * (std::f32::consts::LN_2 / 2.0 * w / w.sin()).sinh();
                let middle = -2.0 * w.cos();
                let above = power(1.0 + alpha * a, middle, 1.0 - alpha * a);
                let below = power(1.0 + alpha / a, middle, 1.0 - alpha / a);
                10.0 * (above / below).log10()
            })
            .sum()
    }

    /// The largest boost anywhere, at least 0.
    pub fn peak(&self) -> f32 {
        // Twelve steps per octave from 20 Hz to 20 kHz.
        (0..120)
            .map(|n| self.response(20.0 * 2_f32.powf(n as f32 / 12.0)))
            .fold(0.0, f32::max)
    }

    /// The preamp as it is applied.
    pub fn volume(&self) -> f32 {
        self.preamp - if self.headroom { self.peak() } else { 0.0 }
    }

    /// Bands keep their place even at 0 dB, so that they can be changed while playing.
    pub(crate) fn chain(&self) -> String {
        // Whole numbers would clip between the filters, and low sample rates don't reach the
        // highest band.
        let mut out = format!(
            "@eq:lavfi=[aformat=sample_fmts=fltp:\
             sample_rates=44100|48000|88200|96000|176400|192000,volume@pre=volume={:.2}dB",
            self.volume()
        );
        for (i, (f, g)) in BANDS.iter().zip(self.bands).enumerate() {
            out += &format!(",equalizer@b{i}=f={f}:t=o:w=1:g={g:.2}");
        }
        // Only for what is still too loud.
        out + ",alimiter=limit=0.97:level=false]"
    }

    /// Commands that turn a running chain of `old` into this one.
    pub(crate) fn changes(&self, old: &Self) -> Vec<[String; 5]> {
        let command = |target: String, param: &str, value: String| {
            ["af-command", "eq", param, &value, &target].map(str::to_owned)
        };
        let mut out: Vec<_> = (0..BANDS.len())
            .filter(|i| self.bands[*i] != old.bands[*i])
            .map(|i| {
                command(
                    format!("equalizer@b{i}"),
                    "gain",
                    format!("{:.2}", self.bands[i]),
                )
            })
            .collect();
        if self.volume() != old.volume() {
            let value = format!("{:.2}dB", self.volume());
            out.push(command("volume@pre".into(), "volume", value));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(band: usize, gain: f32) -> Equalizer {
        let mut e = Equalizer::default();
        e.bands[band] = gain;
        e
    }

    #[test]
    fn a_band_does_what_it_says() {
        for (i, f) in BANDS.into_iter().enumerate() {
            for gain in [-12.0, -3.0, 6.0, 12.0] {
                let e = one(i, gain);
                assert!((e.response(f) - gain).abs() < 0.01, "{f} Hz {gain} dB");
            }
        }
        // Two octaves away hardly anything is left.
        assert!(one(5, 12.0).response(250.0) < 1.5);
        assert_eq!(Equalizer::default().response(440.0), 0.0);
    }

    #[test]
    fn headroom_covers_overlapping_bands() {
        let mut e = one(1, 6.0);
        e.bands[2] = 6.0;
        assert!(e.peak() > 6.5, "{}", e.peak());
        assert!((e.volume() + e.peak()).abs() < 0.01);
        e.headroom = false;
        assert_eq!(e.volume(), 0.0);
        assert_eq!(one(4, -9.0).peak(), 0.0);
    }

    #[test]
    fn only_what_changed_is_sent() {
        let old = Equalizer {
            headroom: false,
            ..Default::default()
        };
        let mut new = old;
        assert!(new.changes(&old).is_empty());
        new.bands[3] = -4.5;
        assert_eq!(
            new.changes(&old),
            [["af-command", "eq", "gain", "-4.50", "equalizer@b3"].map(str::to_owned)]
        );
    }

    #[test]
    fn nonsense_is_tamed() {
        let e = Equalizer {
            preamp: f32::NAN,
            bands: [99.0; 10],
            ..Default::default()
        }
        .sane();
        assert_eq!((e.preamp, e.bands[0]), (0.0, RANGE));
    }
}
