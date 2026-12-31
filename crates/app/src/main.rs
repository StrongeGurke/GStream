//! GStream, a native Jellyfin client.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    #[cfg(not(target_os = "android"))]
    return gstream::main();
    // On Android the app is a library, started by its activity.
    #[cfg(target_os = "android")]
    Ok(())
}
