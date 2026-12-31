//! Minimal hand-written libmpv client bindings, resolved at runtime.

use std::ffi::{c_char, c_double, c_int, c_ulong, c_void};
use std::path::PathBuf;

pub const FORMAT_NONE: c_int = 0;
pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_DOUBLE: c_int = 5;

pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_LOG: c_int = 2;
pub const EVENT_COMMAND_REPLY: c_int = 5;
pub const EVENT_START_FILE: c_int = 6;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_SEEK: c_int = 20;
pub const EVENT_PLAYBACK_RESTART: c_int = 21;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

#[repr(C)]
pub struct RawEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct RawProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct RawLog {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
}

#[repr(C)]
pub struct RawEndFile {
    pub reason: c_int,
    pub error: c_int,
}

pub type Ctx = *mut c_void;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// Function table. The library stays loaded for as long as the table lives.
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            /// Where the render API is looked up too.
            #[cfg_attr(windows, allow(dead_code))]
            lib: libloading::Library,
        }
        impl Api {
            pub fn load() -> Result<Self, String> {
                let mut last = String::from("libmpv not found");
                for path in candidates() {
                    // SAFETY: loading libmpv runs no code with preconditions, and the signatures
                    // below match mpv/client.h (client API 2.x).
                    unsafe {
                        match libloading::Library::new(&path) {
                            Ok(lib) => {
                                return Ok(Self {
                                    $($name: *lib
                                        .get(concat!(stringify!($name), "\0").as_bytes())
                                        .map_err(|e| e.to_string())?,)*
                                    lib,
                                });
                            }
                            Err(e) => last = format!("{}: {e}", path.display()),
                        }
                    }
                }
                Err(last)
            }
        }
    };
}

api! {
    mpv_client_api_version: fn() -> c_ulong;
    mpv_create: fn() -> Ctx;
    mpv_initialize: fn(Ctx) -> c_int;
    mpv_terminate_destroy: fn(Ctx);
    mpv_error_string: fn(c_int) -> *const c_char;
    mpv_free: fn(*mut c_void);
    mpv_set_option_string: fn(Ctx, *const c_char, *const c_char) -> c_int;
    mpv_set_property_async: fn(Ctx, u64, *const c_char, c_int, *mut c_void) -> c_int;
    mpv_get_property_string: fn(Ctx, *const c_char) -> *mut c_char;
    mpv_get_property: fn(Ctx, *const c_char, c_int, *mut c_double) -> c_int;
    mpv_command_async: fn(Ctx, u64, *mut *const c_char) -> c_int;
    mpv_observe_property: fn(Ctx, u64, *const c_char, c_int) -> c_int;
    mpv_request_log_messages: fn(Ctx, *const c_char) -> c_int;
    mpv_wait_event: fn(Ctx, c_double) -> *mut RawEvent;
    mpv_wakeup: fn(Ctx);
}

#[cfg(target_os = "android")]
fn candidates() -> Vec<PathBuf> {
    // By name: Android's linker only looks among the app's own libraries for it.
    vec![PathBuf::from("libmpv.so")]
}

/// The system's own, for the preview and the tests on Linux.
#[cfg(not(any(windows, target_os = "android")))]
fn candidates() -> Vec<PathBuf> {
    vec![PathBuf::from("libmpv.so.2")]
}

/// Next to the executable, or `vendor/` of a source checkout in debug builds. Absolute paths only,
/// so that the Windows DLL search order can't pick up a planted library.
#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join("libmpv-2.dll"));
    }
    #[cfg(debug_assertions)]
    out.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vendor/libmpv-2.dll"
    )));
    out
}

/// The functions of mpv/render.h that draw into a GL context.
#[cfg(not(windows))]
#[derive(Clone, Copy)]
pub struct RenderApi {
    pub create: unsafe extern "C" fn(*mut *mut c_void, Ctx, *mut c_void) -> c_int,
    pub set_update_callback:
        unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    pub update: unsafe extern "C" fn(*mut c_void) -> u64,
    pub render: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    pub free: unsafe extern "C" fn(*mut c_void),
}

#[cfg(not(windows))]
impl Api {
    pub fn render_api(&self) -> Result<RenderApi, String> {
        // SAFETY: the signatures match mpv/render.h (client API 2.x); the pointers are used no
        // longer than `self`, which keeps the library loaded.
        unsafe {
            macro_rules! get {
                ($name:literal) => {
                    *self.lib.get($name).map_err(|e| e.to_string())?
                };
            }
            Ok(RenderApi {
                create: get!(b"mpv_render_context_create\0"),
                set_update_callback: get!(b"mpv_render_context_set_update_callback\0"),
                update: get!(b"mpv_render_context_update\0"),
                render: get!(b"mpv_render_context_render\0"),
                free: get!(b"mpv_render_context_free\0"),
            })
        }
    }
}
