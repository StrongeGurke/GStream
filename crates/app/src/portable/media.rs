//! Stands in for `souvlaki`, the media keys and overlay of Windows. On Android it speaks to the
//! `MediaSession` and the notification of `NowPlaying.java`; elsewhere, in the preview on Linux,
//! there is none.

// The app tells all of it what it tells Windows; not every part means something here.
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

#[cfg(target_os = "android")]
pub use android::{MediaControls, deliver};

#[cfg(target_os = "android")]
mod android {
    use std::sync::Mutex;

    use super::{MediaControlEvent, MediaMetadata, MediaPlayback, PlatformConfig, Unavailable};

    type Handler = Box<dyn Fn(MediaControlEvent) + Send>;
    static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

    /// A button of the notification, the lock screen or a headset.
    pub fn deliver(event: MediaControlEvent) {
        if let Some(handler) = &*HANDLER.lock().unwrap_or_else(|e| e.into_inner()) {
            handler(event);
        }
    }

    pub struct MediaControls;

    impl MediaControls {
        pub fn new(_: PlatformConfig) -> Result<Self, Unavailable> {
            Ok(Self)
        }

        pub fn attach(
            &mut self,
            handler: impl Fn(MediaControlEvent) + Send + 'static,
        ) -> Result<(), Unavailable> {
            *HANDLER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(handler));
            Ok(())
        }

        pub fn set_metadata(&mut self, m: MediaMetadata) -> Result<(), Unavailable> {
            crate::droid::media_show(
                m.title.unwrap_or_default(),
                m.artist.unwrap_or_default(),
                m.album.unwrap_or_default(),
                m.duration.unwrap_or_default(),
            );
            Ok(())
        }

        pub fn set_playback(&mut self, playback: MediaPlayback) -> Result<(), Unavailable> {
            match playback {
                MediaPlayback::Stopped => crate::droid::media_stop(),
                MediaPlayback::Paused { progress } => {
                    crate::droid::media_state(false, progress.map(|p| p.0).unwrap_or_default());
                }
                MediaPlayback::Playing { progress } => {
                    crate::droid::media_state(true, progress.map(|p| p.0).unwrap_or_default());
                }
            }
            Ok(())
        }
    }
}

/// Never exists: `new` fails.
#[cfg(not(target_os = "android"))]
pub enum MediaControls {}

#[cfg(not(target_os = "android"))]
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
