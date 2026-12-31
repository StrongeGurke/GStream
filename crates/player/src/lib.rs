//! Native playback on top of libmpv.
//!
//! libmpv decodes on the GPU and presents through its own D3D11 swapchain into a child window
//! ([`host::HostWindow`]); the egui UI is composited above it. See `docs/decisions/0001-stack.md`.

pub mod equalizer;
mod ffi;
#[cfg_attr(target_os = "android", path = "host_android.rs")]
#[cfg_attr(not(any(windows, target_os = "android")), path = "host_none.rs")]
pub mod host;
mod options;
mod player;

pub use equalizer::Equalizer;
pub use options::{HwDecoder, PlayerOptions, Quality, Upscaler};
pub use player::{
    EndReason, Event, Fault, LoadRequest, Player, PlayerError, State, Support, Track, TrackKind,
};
#[cfg(target_os = "android")]
pub use player::{pause_all, set_ca_file, set_java_vm, set_surface, set_surface_size};
