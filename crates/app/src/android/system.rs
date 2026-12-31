//! Small pieces of Android integration, with the interface of the Windows `system.rs`.

use std::ffi::c_void;

use eframe::egui_wgpu::RenderState;

use super::android::bridge;
use crate::cx::Gpu;

/// Graphics cards, without software renderers and duplicates.
pub fn gpus(rs: &RenderState) -> Vec<Gpu> {
    let i = rs.adapter.get_info();
    if format!("{:?}", i.device_type) == "Cpu" {
        return Vec::new();
    }
    vec![Gpu {
        active: true,
        vendor: i.vendor,
        discrete: false,
        name: i.name,
    }]
}

/// Android has its own battery saver.
pub fn efficiency(_on: bool) {}

/// Time of day in seconds since midnight, as the clock of the device shows it.
pub fn time_of_day() -> u32 {
    use chrono::Timelike;
    chrono::Local::now().num_seconds_from_midnight()
}

/// Language of the system, like `de-DE`.
pub fn language() -> String {
    static FOUND: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(found) = FOUND.get() {
        return found.clone();
    }
    match bridge::text("language", "") {
        Some(found) => FOUND.get_or_init(|| found).clone(),
        None => "en".into(),
    }
}

/// Processor name, logical processors, memory in GB and whether it runs on battery.
pub fn machine() -> (String, usize, f32, bool) {
    // Name, memory in bytes and `1` for battery, one per line.
    let answer = bridge::text("machine", "").unwrap_or_default();
    let mut lines = answer.lines();
    let name = lines.next().unwrap_or("Unknown processor").to_owned();
    let memory: u64 = lines.next().and_then(|l| l.parse().ok()).unwrap_or(0);
    let battery = lines.next() == Some("1");
    (
        name,
        std::thread::available_parallelism().map_or(1, usize::from),
        memory as f32 / (1u64 << 30) as f32,
        battery,
    )
}

/// For diagnostics, like `Android 14 (API 34), Google Pixel 8`.
pub fn windows_version() -> String {
    bridge::text("version", "").unwrap_or_else(|| "Android".into())
}

/// Where the app may write files that the user can reach.
pub fn downloads() -> Option<std::path::PathBuf> {
    bridge::text("folder", "Download").map(Into::into)
}

pub fn pictures() -> Option<std::path::PathBuf> {
    bridge::text("folder", "Pictures").map(Into::into)
}

/// Whether animations are switched on in the accessibility settings.
pub fn animations() -> bool {
    bridge::text("animations", "").as_deref() != Some("0")
}

pub fn animate_window(_window: *mut c_void, _on: bool) {}

/// Puts the app in the background.
pub fn hide_window(_window: *mut c_void) {
    bridge::tell("background", "");
}

/// Text size from the accessibility settings, 1 to 2.25.
pub fn text_scale() -> f32 {
    bridge::text("font_scale", "")
        .and_then(|s| s.parse::<f32>().ok())
        .map_or(1.0, |s| s.clamp(1.0, 2.25))
}

pub fn set_window(_window: *mut c_void) {}

/// Keeps the app out of screenshots, recordings and the list of recent apps.
pub fn hide_from_capture(on: bool) -> bool {
    bridge::text("secure", if on { "1" } else { "0" }).is_some()
}

/// Lets the user pick a picture. Blocks until the dialog closes, so not for the UI thread.
pub fn pick_picture() -> Option<std::path::PathBuf> {
    bridge::text("pick", "image/*").map(Into::into)
}

/// The same for a pet pack.
pub fn pick_pack() -> Option<std::path::PathBuf> {
    bridge::text("pick", "*/*").map(Into::into)
}

/// Only the updater of the Windows version waits for another process.
pub fn wait_for_exit(_pid: u32) -> bool {
    true
}

/// There is no list of installed programs to write the version into.
pub fn set_installed_version(_home: &std::path::Path, _version: &str) {}
