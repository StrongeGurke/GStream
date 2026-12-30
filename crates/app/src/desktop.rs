//! What ties GStream into the Windows desktop: the menu of its taskbar button, controllers and
//! notifications. Everything can be switched off, and none of it runs while GStream doesn't.

pub mod calls;
pub mod jump;
pub mod pad;
pub mod toast;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desktop {
    /// Titles in the menu of the taskbar button. Its commands stay either way.
    pub jump_titles: bool,
    pub controller: bool,
    pub notify: Notify,
    /// Requests that were still open when GStream last looked, by their TMDB number.
    pub waiting: Vec<u64>,
}

/// What Windows notifications are shown for, while GStream runs but isn't in front.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notify {
    pub on: bool,
    pub updates: bool,
    pub requests: bool,
    pub library: bool,
    /// Which events are on was decided once; they start switched on together with `on`.
    pub chosen: bool,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            jump_titles: true,
            controller: true,
            notify: Notify::default(),
            waiting: Vec::new(),
        }
    }
}

impl Notify {
    /// Switching it on for the first time means all of it.
    pub fn settle(&mut self) {
        if self.on && !self.chosen {
            (self.updates, self.requests, self.library, self.chosen) = (true, true, true, true);
        }
    }
}
