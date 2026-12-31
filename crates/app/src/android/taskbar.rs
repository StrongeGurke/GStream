//! Android has no taskbar. The counterpart of its progress is the media session, which shows the
//! title in the notification shade and takes the buttons of headphones.

use std::ffi::c_void;

use super::android::bridge;
use crate::playback::Playback;

pub struct Taskbar {
    shown: Option<(String, bool)>,
}

impl Taskbar {
    pub fn new(_window: *mut c_void) -> Self {
        Self { shown: None }
    }

    pub fn update(&mut self, _on: bool, pb: &Playback) {
        // Title and whether it plays; the position is not worth a call on every frame.
        let now = pb
            .current
            .is_some()
            .then_some(())
            .and_then(|()| pb.current.as_ref())
            .map(|c| (c.item.name.clone(), !pb.state.paused));
        if now == self.shown {
            return;
        }
        match &now {
            Some((title, playing)) => {
                bridge::call("playing", title, &[u8::from(*playing)]);
            }
            None => bridge::tell("stopped", ""),
        }
        self.shown = now;
    }
}
