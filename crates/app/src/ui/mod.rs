pub mod analyzer;
pub mod asked;
pub mod back;
pub mod collection;
pub mod cover;
pub mod cute;
pub mod dashboard;
pub mod desktop;
pub mod detail;
pub mod diagnostics;
pub mod dialogs;
pub mod discord;
pub mod discover;
pub mod equalizer;
pub mod errand;
pub mod explore;
mod finder;
pub mod hardware;
pub mod hints;
pub mod home;
mod impact;
pub mod island;
pub mod library;
pub mod live;
pub mod login;
pub mod motion;
pub mod now_playing;
pub mod offer;
pub mod onion;
pub mod pet;
pub mod poring;
pub mod privacy;
pub mod profile;
pub mod recovery;
pub mod report;
mod requests;
pub mod scroll;
pub mod search;
pub mod security;
pub mod settings;
pub mod setup;
pub mod sprite;
pub mod stats;
pub mod status;
pub mod studio;
pub mod symbol;
pub mod taste;
pub mod tor;
pub mod touch;
pub mod trakt;
pub mod update;
pub mod video;
pub mod viewer;
pub mod widgets;

/// Whether something this wide is laid out for a phone. Never on Windows: a large interface size
/// makes even its smallest window narrow in points, and it keeps its layout.
pub fn phone(width: f32, below: f32) -> bool {
    TOUCH && width < below
}

/// Whether a finger is what moves things: everywhere but on Windows.
pub const TOUCH: bool = cfg!(not(windows));
