//! The questions `system.rs` answers on Windows, for the other systems.

use std::ffi::c_void;
use std::path::PathBuf;

use crate::droid;

pub fn black_frame(_window: *mut c_void) {}

/// Android decides by itself how fast the cores run.
pub fn efficiency(_on: bool) {}

/// Time of day in seconds since midnight.
pub fn time_of_day() -> u32 {
    use chrono::Timelike as _;
    chrono::Local::now().num_seconds_from_midnight()
}

/// Language of the system, like `de-DE`.
pub fn language() -> String {
    droid::device().language
}

/// Processor name, logical processors, memory in GB and whether it runs on battery.
pub fn machine() -> (String, usize, f32, bool) {
    let d = droid::device();
    (
        d.processor,
        std::thread::available_parallelism().map_or(1, usize::from),
        d.memory_bytes as f32 / (1u64 << 30) as f32,
        d.on_battery,
    )
}

/// For diagnostics, like `Android 15 (API 35), Pixel 8`.
pub fn os_version() -> String {
    droid::device().system
}

pub fn downloads() -> Option<PathBuf> {
    droid::files_of_user("Download")
}

pub fn pictures() -> Option<PathBuf> {
    droid::files_of_user("Pictures")
}

pub fn set_installed_version(_home: &std::path::Path, _version: &str) {}

pub fn wait_for_exit(_pid: u32) -> bool {
    true
}

/// Whether animations are switched on in the settings of the system.
pub fn animations() -> bool {
    droid::device().animations
}

pub fn animate_window(_window: *mut c_void, _on: bool) {}

pub fn hide_window(_window: *mut c_void) {}

/// Text size from the settings of the system.
pub fn text_scale() -> f32 {
    droid::device().font_scale.clamp(1.0, 2.25)
}

pub fn set_window(_window: *mut c_void) {}

/// Keeps the window out of screenshots, recordings and the list of recent apps.
pub fn hide_from_capture(on: bool) -> bool {
    droid::set_secure(on)
}

/// Lets the user pick a picture. Blocks until the picker closes, so not for the UI thread.
pub fn pick_picture() -> Option<PathBuf> {
    droid::pick_file("image/*")
}

/// The same for a pet pack.
pub fn pick_pack() -> Option<PathBuf> {
    droid::pick_file("*/*")
}
