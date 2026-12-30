//! Async Jellyfin API client. Endpoints were checked against the OpenAPI document of
//! Jellyfin 12.4; older servers are untested.

mod account;
pub mod ai;
mod check;
mod client;
pub mod discover;
mod discovery;
mod error;
mod for_you;
mod library;
mod live;
pub mod models;
pub mod net;
mod playback;
mod relay;
pub mod services;
mod session;
mod socket;
pub mod taste;
pub mod trakt;
pub mod update;

pub use check::ServerSettings;
pub use client::{Client, DeviceInfo, probe};
pub use discovery::{Discovered, discover};
pub use error::{Error, Result};
pub use for_you::{ForYou, is_streamed};
pub use library::{CollectionInfo, CollectionOrder, ItemQuery, SortBy};
pub use playback::{
    Capabilities, Conversion, Delivery, PlayMethod, PlaybackReport, PlaybackRequest, Refusal,
    Stream, device_profile,
};
pub use relay::Relay;
pub use socket::{ServerEvent, SyncCommand, SyncCommandKind, SyncUpdate, listen};
pub use update::{Release, Source, releases};

/// Jellyfin measures time in 100 ns ticks.
pub const TICKS_PER_SECOND: f64 = 10_000_000.0;

pub fn to_ticks(seconds: f64) -> i64 {
    (seconds.max(0.0) * TICKS_PER_SECOND) as i64
}

pub fn from_ticks(ticks: i64) -> f64 {
    ticks as f64 / TICKS_PER_SECOND
}
