//! The desktop program. Everything is in the library, which Android loads by itself.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    gstream::main()
}
