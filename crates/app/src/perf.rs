//! How long frames take and what they cost, for comparing before and after. Off unless the
//! environment variable `GSTREAM_PERF` is set or a file `perf` lies beside the settings; then a
//! line every few seconds goes to the log (`adb logcat -s GStream` on Android).

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui::Context;

const EVERY: Duration = Duration::from_secs(5);

/// Whether somebody is measuring, asked once.
pub fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| {
        std::env::var_os("GSTREAM_PERF").is_some()
            || crate::config::Config::path()
                .with_file_name("perf")
                .exists()
    })
}

#[derive(Default)]
pub struct Perf {
    on: bool,
    /// Milliseconds of each frame: building the interface, and all of the CPU's work.
    ui: Vec<f32>,
    frame: Vec<f32>,
    since: Option<Instant>,
    /// Bytes of textures at the last frame, and the most that came new in one frame.
    held: usize,
    arrived: usize,
}

impl Perf {
    pub fn new() -> Self {
        Self {
            on: wanted(),
            ..Default::default()
        }
    }

    /// After a frame was built, which took `ui`. `cpu` is what eframe counted for the one before.
    pub fn frame(&mut self, ctx: &Context, ui: Duration, cpu: Option<f32>) {
        if !self.on {
            return;
        }
        self.ui.push(ui.as_secs_f32() * 1000.0);
        if let Some(cpu) = cpu {
            self.frame.push(cpu * 1000.0);
        }
        // What is new has to go to the graphics chip within this frame.
        let textures: usize = (ctx.tex_manager().read().allocated())
            .map(|(_, t)| t.bytes_used())
            .sum();
        self.arrived = self.arrived.max(textures.saturating_sub(self.held));
        self.held = textures;
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() < EVERY {
            return;
        }
        let slow = self.frame.iter().filter(|ms| **ms > 16.7).count();
        log::info!(
            "perf: frames={} ui_ms {} frame_ms {} over_16ms={slow} textures_mb={:.1} upload_max_mb={:.2} rss_mb={} requests={}",
            self.ui.len(),
            spread(&mut self.ui),
            spread(&mut self.frame),
            textures as f64 / 1e6,
            self.arrived as f64 / 1e6,
            resident_mb(),
            gstream_api::net::requests_sent(),
        );
        self.ui.clear();
        self.frame.clear();
        self.arrived = 0;
        self.since = Some(Instant::now());
    }
}

/// `p50/p95/max`.
fn spread(ms: &mut [f32]) -> String {
    ms.sort_by(f32::total_cmp);
    let at = |share: usize| ms.get(ms.len().saturating_sub(1) * share / 100).copied();
    format!(
        "{:.2}/{:.2}/{:.2}",
        at(50).unwrap_or(0.0),
        at(95).unwrap_or(0.0),
        at(100).unwrap_or(0.0)
    )
}

/// Memory the process holds, on Linux and Android. 0 elsewhere.
fn resident_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = (status.lines())
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok());
    kb.unwrap_or(0) / 1024
}

#[cfg(test)]
mod tests {
    #[test]
    fn spread_of_frame_times() {
        let mut ms = [4.0, 1.0, 3.0, 2.0, 100.0];
        assert_eq!(super::spread(&mut ms), "3.00/4.00/100.00");
        assert_eq!(super::spread(&mut []), "0.00/0.00/0.00");
    }
}
