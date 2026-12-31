//! Where the video goes on Android: a `SurfaceView` below the interface, the counterpart of the child
//! window on Windows. The app owns the view and tells this module about it; mpv gets its surface.

use std::ffi::c_void;
use std::sync::Mutex;

/// How the app moves and shows the view. Both are called on the UI thread.
#[derive(Clone, Copy)]
pub struct View {
    /// Position and size in physical pixels, relative to the window.
    pub place: fn(i32, i32, i32, i32),
    pub visible: fn(bool),
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

pub fn set_view(view: View) {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = Some(view);
}

fn view() -> Option<View> {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct HostWindow {
    rect: (i32, i32, i32, i32),
    visible: bool,
}

impl HostWindow {
    /// `parent` is a matter of Windows.
    pub fn new(_parent: *mut c_void) -> Option<Self> {
        Some(Self {
            rect: (0, 0, 0, 0),
            visible: false,
        })
    }

    /// The surface as mpv takes it, 0 while there is none.
    pub fn wid(&self) -> isize {
        crate::player::surface()
    }

    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let rect = (x, y, w.max(1), h.max(1));
        if rect != self.rect {
            self.rect = rect;
            if let Some(v) = view() {
                (v.place)(rect.0, rect.1, rect.2, rect.3);
            }
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        if visible != self.visible {
            self.visible = visible;
            if let Some(v) = view() {
                (v.visible)(visible);
            }
        }
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        self.set_visible(false);
    }
}
