//! Stands in for `souvlaki`, the media keys and overlay of Windows. Android's counterpart, a
//! `MediaSession` with a notification, isn't built yet, see docs/ANDROID.md.

// It takes what the app tells Windows and drops it.
#![allow(dead_code)]

use std::ffi::c_void;
use std::time::Duration;

pub struct PlatformConfig<'a> {
    pub display_name: &'a str,
    pub dbus_name: &'a str,
    pub hwnd: Option<*mut c_void>,
}

pub struct MediaPosition(pub Duration);

pub struct MediaMetadata<'a> {
    pub title: Option<&'a str>,
    pub album: Option<&'a str>,
    pub artist: Option<&'a str>,
    pub cover_url: Option<&'a str>,
    pub duration: Option<Duration>,
}

#[derive(PartialEq)]
pub enum SeekDirection {
    Forward,
    Backward,
}

pub enum MediaControlEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    Seek(SeekDirection),
    SeekBy(SeekDirection, Duration),
    SetPosition(MediaPosition),
    Raise,
    Quit,
    SetVolume(f64),
    OpenUri(String),
}

pub enum MediaPlayback {
    Stopped,
    Paused { progress: Option<MediaPosition> },
    Playing { progress: Option<MediaPosition> },
}

#[derive(Debug)]
pub struct Unavailable;

/// Never exists: `new` fails.
pub enum MediaControls {}

impl MediaControls {
    pub fn new(_: PlatformConfig) -> Result<Self, Unavailable> {
        Err(Unavailable)
    }

    pub fn attach(
        &mut self,
        _: impl Fn(MediaControlEvent) + Send + 'static,
    ) -> Result<(), Unavailable> {
        match *self {}
    }

    pub fn set_metadata(&mut self, _: MediaMetadata) -> Result<(), Unavailable> {
        match *self {}
    }

    pub fn set_playback(&mut self, _: MediaPlayback) -> Result<(), Unavailable> {
        match *self {}
    }
}
