//! For platforms without a place for video, which only build the app to test its logic.

use std::ffi::c_void;

pub struct HostWindow;

impl HostWindow {
    pub fn new(_parent: *mut c_void) -> Option<Self> {
        None
    }

    pub fn wid(&self) -> isize {
        0
    }

    pub fn place(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) {}

    pub fn set_visible(&mut self, _visible: bool) {}
}
