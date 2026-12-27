//! Progress of what is playing, on the app's button in the Windows taskbar.

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    ITaskbarList3, TBPF_ERROR, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TaskbarList,
};

use crate::playback::Playback;

/// Steps of the bar. The button is hardly wider, so more would only cost calls.
const STEPS: f64 = 200.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Shown {
    #[default]
    Nothing,
    Playing(u64),
    Paused(u64),
    Failed,
}

fn wanted(on: bool, playing: bool, failed: bool, paused: bool, at: f64, length: f64) -> Shown {
    if !on || !playing {
        return Shown::Nothing;
    }
    if failed {
        return Shown::Failed;
    }
    // Live channels and files that are still opening have no end.
    if !(length.is_finite() && length > 0.0) {
        return Shown::Nothing;
    }
    let step = ((at / length).clamp(0.0, 1.0) * STEPS).round() as u64;
    if paused {
        Shown::Paused(step)
    } else {
        Shown::Playing(step)
    }
}

pub struct Taskbar {
    hwnd: HWND,
    list: Option<ITaskbarList3>,
    shown: Shown,
}

impl Taskbar {
    pub fn new(hwnd: *mut c_void) -> Self {
        Self {
            hwnd: HWND(hwnd),
            list: None,
            shown: Shown::Nothing,
        }
    }

    pub fn update(&mut self, on: bool, pb: &Playback) {
        let shown = wanted(
            on,
            pb.current.is_some(),
            pb.failure.is_some(),
            pb.state.paused,
            pb.state.position,
            pb.duration(),
        );
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        if self.list.is_none() {
            // SAFETY: the window library has initialized COM on this thread. Without a taskbar,
            // as in Windows Sandbox shells, there is just no progress.
            self.list = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }
                .and_then(|list: ITaskbarList3| unsafe { list.HrInit() }.map(|()| list))
                .inspect_err(|e| log::debug!("no taskbar progress: {e}"))
                .ok();
        }
        let Some(list) = &self.list else { return };
        let (state, step) = match shown {
            Shown::Nothing => (TBPF_NOPROGRESS, None),
            Shown::Playing(n) => (TBPF_NORMAL, Some(n)),
            Shown::Paused(n) => (TBPF_PAUSED, Some(n)),
            Shown::Failed => (TBPF_ERROR, Some(STEPS as u64)),
        };
        // SAFETY: our own window; both calls only post to the taskbar.
        let result = unsafe {
            list.SetProgressState(self.hwnd, state)
                .and_then(|()| match step {
                    Some(n) => list.SetProgressValue(self.hwnd, n, STEPS as u64),
                    None => Ok(()),
                })
        };
        if let Err(e) = result {
            log::debug!("taskbar progress: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_playback_and_resets() {
        let at = |paused, at, length| wanted(true, true, false, paused, at, length);
        assert_eq!(at(false, 50.0, 100.0), Shown::Playing(100));
        assert_eq!(at(true, 50.0, 100.0), Shown::Paused(100));
        assert_eq!(at(false, 120.0, 100.0), Shown::Playing(200));
        // Live, and still opening.
        assert_eq!(at(false, 50.0, 0.0), Shown::Nothing);
        assert_eq!(at(false, 50.0, f64::NAN), Shown::Nothing);
        assert_eq!(wanted(true, true, true, false, 5.0, 0.0), Shown::Failed);
        assert_eq!(wanted(true, false, false, false, 5.0, 9.0), Shown::Nothing);
        assert_eq!(wanted(false, true, false, false, 5.0, 9.0), Shown::Nothing);
    }
}
