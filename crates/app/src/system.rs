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
