//! Where Windows has a child window for the video, other systems draw it with the interface (see
//! [`crate::VideoOutput`]). This keeps the same shape for the code that manages playback.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

static DRAWN: AtomicBool = AtomicBool::new(false);

/// Says that the interface is drawn with OpenGL, so video can be drawn into it. Without it, as in
/// tests, there is nowhere to show video, like a window that couldn't be made on Windows.
pub fn enable() {
    DRAWN.store(true, Ordering::Release);
}

pub struct HostWindow;

impl HostWindow {
    pub fn new(_parent: *mut c_void) -> Option<Self> {
        DRAWN.load(Ordering::Acquire).then_some(Self)
    }

    /// Any value asks the player for a video output.
    pub fn wid(&self) -> isize {
        1
    }

    pub fn place(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) {}

    pub fn set_visible(&mut self, _visible: bool) {}
}
