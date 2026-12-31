//! GStream, a native Jellyfin client.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result {
    gstream_app::run()
}

#[cfg(target_os = "android")]
fn main() {}
