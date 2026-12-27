//! Small pieces of Windows integration.

use std::ffi::c_void;

use eframe::egui_wgpu::RenderState;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

use crate::cx::Gpu;

/// Graphics cards, without software renderers and duplicates.
pub fn gpus(rs: &RenderState) -> Vec<Gpu> {
    let active = rs.adapter.get_info();
    let mut out: Vec<Gpu> = Vec::new();
    for a in std::iter::once(&rs.adapter).chain(&rs.available_adapters) {
        let i = a.get_info();
        let kind = format!("{:?}", i.device_type);
        if kind == "Cpu" || out.iter().any(|g| g.name == i.name) {
            continue;
        }
        out.push(Gpu {
            active: i.name == active.name,
            vendor: i.vendor,
            discrete: kind == "DiscreteGpu",
            name: i.name,
        });
    }
    out
}

/// Black title bar and border, so the window reads as one AMOLED surface.
pub fn black_frame(hwnd: *mut c_void) {
    const DARK_MODE: u32 = 20;
    const BORDER_COLOR: u32 = 34;
    const CAPTION_COLOR: u32 = 35;
    for (attribute, value) in [(DARK_MODE, 1u32), (BORDER_COLOR, 0), (CAPTION_COLOR, 0)] {
        // SAFETY: valid window handle; the attribute takes a 4-byte value. Older Windows
        // versions reject unknown attributes, which is fine.
        unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const value).cast(), 4) };
    }
}

/// Asks Windows to run the process at its most efficient, slower clock speed ("EcoQoS").
pub fn efficiency(on: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        ProcessPowerThrottling, SetProcessInformation,
    };
    static CURRENT: AtomicBool = AtomicBool::new(false);
    if CURRENT.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        // Control mask 0 hands the decision back to Windows.
        ControlMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
        StateMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: the struct matches the information class and its size.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        )
    };
}
