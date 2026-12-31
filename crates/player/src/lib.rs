//! Native playback on top of libmpv.
//!
//! On Windows libmpv decodes on the GPU and presents through its own D3D11 swapchain into a child
//! window ([`host::HostWindow`]); the egui UI is composited above it. See
//! `docs/decisions/0001-stack.md`. On Android it draws through its OpenGL render API into the
//! interface's own frame.

pub mod equalizer;
mod ffi;
#[cfg_attr(not(windows), path = "host_gl.rs")]
pub mod host;
mod options;
mod player;
#[cfg(not(windows))]
mod video;

pub use equalizer::Equalizer;
pub use options::{HwDecoder, PlayerOptions, Quality, Upscaler};
#[cfg(target_os = "android")]
pub use player::set_java_vm;
pub use player::{
    EndReason, Event, Fault, LoadRequest, Player, PlayerError, State, Support, Track, TrackKind,
};
#[cfg(not(windows))]
pub use player::{pause_all, set_ca_file};
#[cfg(not(windows))]
pub use video::VideoOutput;
