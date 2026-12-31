//! Where Windows has a child window for the video, other systems draw it with the interface (see
//! [`crate::VideoOutput`]). This keeps the same shape for the code that manages playback.

use std::ffi::c_void;

pub struct HostWindow;

impl HostWindow {
    pub fn new(_parent: *mut c_void) -> Option<Self> {
        Some(Self)
    }

    /// Any value asks the player for a video output.
    pub fn wid(&self) -> isize {
        1
    }

    pub fn place(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) {}

    pub fn set_visible(&mut self, _visible: bool) {}
}
