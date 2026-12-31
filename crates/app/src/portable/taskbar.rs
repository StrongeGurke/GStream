//! Only Windows has a taskbar button to show progress on.

use std::ffi::c_void;

use crate::playback::Playback;

pub struct Taskbar;

impl Taskbar {
    pub fn new(_window: *mut c_void) -> Self {
        Self
    }

    pub fn update(&mut self, _on: bool, _pb: &Playback) {}
}
