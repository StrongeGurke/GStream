//! The video surface below the UI on Android, the counterpart of `host.rs`.
//!
//! The activity owns one `SurfaceView` behind the interface for as long as it lives. This only
//! keeps which surface mpv renders into and where the video belongs on it. No JNI here: the app
//! hands the surface in and reads the place back.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};

/// A JNI global reference to the `android.view.Surface`, or 0.
static SURFACE: AtomicIsize = AtomicIsize::new(0);
static PLACE: Mutex<Option<Place>> = Mutex::new(None);

/// Left, top, width and height in physical pixels of the window.
pub type Place = (i32, i32, i32, i32);

/// Called by the app when the activity made or lost the surface.
pub fn set_surface(global_ref: isize) {
    SURFACE.store(global_ref, Ordering::Release);
}

/// The surface to render into, 0 while there is none.
pub fn surface() -> isize {
    SURFACE.load(Ordering::Acquire)
}

/// Where the video belongs, `None` while nothing of it shows.
pub fn placement() -> Option<Place> {
    *PLACE.lock().unwrap_or_else(|e| e.into_inner())
}

fn put(place: Option<Place>) {
    *PLACE.lock().unwrap_or_else(|e| e.into_inner()) = place;
}

pub struct HostWindow {
    rect: Place,
    visible: bool,
}

impl HostWindow {
    /// `_parent` is unused: there is only the one surface of the activity.
    pub fn new(_parent: *mut c_void) -> Option<Self> {
        (surface() != 0).then_some(Self {
            rect: (0, 0, 16, 16),
            visible: false,
        })
    }

    pub fn wid(&self) -> isize {
        surface()
    }

    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.rect = (x, y, w.max(1), h.max(1));
        if self.visible {
            put(Some(self.rect));
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        put(visible.then_some(self.rect));
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        put(None);
    }
}
