//! Native playback on top of libmpv.
//!
//! libmpv decodes on the GPU and presents through its own D3D11 swapchain into a child window
//! ([`host::HostWindow`]); the egui UI is composited above it. See `docs/decisions/0001-stack.md`.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::set_java_vm;
pub mod equalizer;
mod ffi;
#[cfg_attr(not(windows), path = "host_android.rs")]
pub mod host;
mod options;
mod player;

pub use equalizer::Equalizer;
pub use options::{HwDecoder, PlayerOptions, Quality, Upscaler};
pub use player::{
    EndReason, Event, Fault, LoadRequest, Player, PlayerError, State, Support, Track, TrackKind,
};
