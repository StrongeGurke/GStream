//! Child window that hosts the video below the UI.

use std::ffi::c_void;
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_BOTTOM, RegisterClassW, SW_HIDE,
    SW_SHOWNA, SWP_NOACTIVATE, SetWindowPos, ShowWindow, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_DISABLED,
};

/// Must be created, used and dropped on the UI thread. It is disabled, so mouse and keyboard
/// input falls through to the parent window and egui stays in charge of all interaction.
pub struct HostWindow {
    hwnd: HWND,
    rect: (i32, i32, i32, i32),
    visible: bool,
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: plain forwarding of the arguments we were called with.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

impl HostWindow {
    /// `parent` must be a live HWND owned by the calling thread.
    // The handle is only passed on to Windows, which validates it.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn new(parent: *mut c_void) -> Option<Self> {
        static CLASS: Once = Once::new();
        let class: Vec<u16> = "GStreamVideoHost\0".encode_utf16().collect();
        // SAFETY: standard window creation; `class` outlives both calls.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            CLASS.call_once(|| {
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: instance,
                    hbrBackground: GetStockObject(BLACK_BRUSH),
                    lpszClassName: class.as_ptr(),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
            });
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                16,
                16,
                parent,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        (!hwnd.is_null()).then_some(Self {
            hwnd,
            rect: (0, 0, 16, 16),
            visible: false,
        })
    }

    pub fn wid(&self) -> isize {
        self.hwnd as isize
    }

    /// Places the video, in physical pixels relative to the parent's client area.
    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let rect = (x, y, w.max(1), h.max(1));
        if rect != self.rect {
            self.rect = rect;
            // SAFETY: `hwnd` is live until drop.
            unsafe { SetWindowPos(self.hwnd, HWND_BOTTOM, x, y, rect.2, rect.3, SWP_NOACTIVATE) };
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        if visible != self.visible {
            self.visible = visible;
            // SAFETY: `hwnd` is live until drop.
            unsafe { ShowWindow(self.hwnd, if visible { SW_SHOWNA } else { SW_HIDE }) };
        }
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        // SAFETY: created by us on this thread; harmless if the parent destroyed it already.
        unsafe { DestroyWindow(self.hwnd) };
    }
}
