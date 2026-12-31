//! Video through libmpv's OpenGL render API, for Android (and the preview on Linux).
//!
//! There is no window of its own: the app draws the video into an off-screen framebuffer of the
//! interface's GL context and copies it below the interface. MediaCodec frames arrive there without
//! a copy through AImageReader. See docs/ANDROID-TECHNICAL-RESEARCH.md.
//!
//! All calls must be made on the thread whose GL context is current, which for eframe is the
//! interface thread while a frame is built.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::ffi::{Ctx, RenderApi};

const PARAM_INVALID: c_int = 0;
const PARAM_API_TYPE: c_int = 1;
const PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const PARAM_OPENGL_FBO: c_int = 3;
const PARAM_FLIP_Y: c_int = 4;
const PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
const UPDATE_FRAME: u64 = 1;

#[repr(C)]
pub(crate) struct Param {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct InitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    ctx: *mut c_void,
}

#[repr(C)]
struct Fbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type Wake = Box<dyn Fn() + Send + Sync>;

struct Inner {
    api: RenderApi,
    context: *mut c_void,
    /// Referenced by mpv until the context is freed.
    _wake: Box<Wake>,
}

// SAFETY: the handle is only used under the mutex, and by contract on the GL thread.
unsafe impl Send for Inner {}

/// The video output of one player. Cheap to clone, and harmless once the player is gone.
#[derive(Clone)]
pub struct VideoOutput(Arc<Mutex<Option<Inner>>>);

unsafe extern "C" fn updated(ctx: *mut c_void) {
    // SAFETY: `ctx` is the box kept in `Inner` for as long as mpv can call this.
    let wake = unsafe { &*ctx.cast::<Wake>() };
    wake();
}

impl VideoOutput {
    /// `mpv` must be an initialised handle with `vo=libmpv`, and a GL context must be current.
    ///
    /// # Safety
    /// The result has to be freed with [`Self::free`] before the handle is destroyed.
    pub(crate) unsafe fn new(
        api: RenderApi,
        mpv: Ctx,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let loader = loader().ok_or("OpenGL ES isn't there")?;
        let mut init = InitParams {
            get_proc_address: proc_address,
            ctx: (loader as *const Loader).cast_mut().cast(),
        };
        let kind = c"opengl";
        let mut params = [
            Param {
                kind: PARAM_API_TYPE,
                data: kind.as_ptr().cast_mut().cast(),
            },
            Param {
                kind: PARAM_OPENGL_INIT_PARAMS,
                data: (&raw mut init).cast(),
            },
            Param {
                kind: PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let mut context = ptr::null_mut();
        // SAFETY: valid handle; the parameters live through the call and end with INVALID.
        let rc = unsafe { (api.create)(&mut context, mpv, params.as_mut_ptr().cast()) };
        if rc < 0 || context.is_null() {
            return Err(format!("the video output couldn't be set up ({rc})"));
        }
        let wake: Box<Wake> = Box::new(Box::new(wake));
        // SAFETY: the box outlives the context, see `Inner`.
        unsafe {
            (api.set_update_callback)(context, Some(updated), (&raw const *wake).cast_mut().cast());
        }
        Ok(Self(Arc::new(Mutex::new(Some(Inner {
            api,
            context,
            _wake: wake,
        })))))
    }

    fn inner(&self) -> MutexGuard<'_, Option<Inner>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether there is a picture to draw that wasn't drawn yet. Without one, what was drawn last
    /// still stands and only has to be copied, which spares the GPU while the controls animate.
    pub fn has_news(&self) -> bool {
        self.inner()
            .as_ref()
            // SAFETY: live context.
            .is_some_and(|i| unsafe { (i.api.update)(i.context) } & UPDATE_FRAME != 0)
    }

    /// Draws the current picture into the framebuffer `fbo` of the given size, upright. Changes the
    /// GL state. False once the player is gone.
    pub fn render(&self, fbo: u32, width: i32, height: i32) -> bool {
        let inner = self.inner();
        let Some(inner) = inner.as_ref() else {
            return false;
        };
        let mut target = Fbo {
            fbo: fbo as c_int,
            w: width,
            h: height,
            internal_format: 0,
        };
        // Row 0 of a framebuffer is the bottom in OpenGL, and the app copies it to the screen
        // as it is.
        let mut flip: c_int = 1;
        // Never wait on the interface thread for the right moment.
        let mut block: c_int = 0;
        let mut params = [
            Param {
                kind: PARAM_OPENGL_FBO,
                data: (&raw mut target).cast(),
            },
            Param {
                kind: PARAM_FLIP_Y,
                data: (&raw mut flip).cast(),
            },
            Param {
                kind: PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&raw mut block).cast(),
            },
            Param {
                kind: PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        // SAFETY: live context; the parameters live through the call.
        unsafe { (inner.api.render)(inner.context, params.as_mut_ptr().cast()) >= 0 }
    }

    pub(crate) fn free(&self) {
        if let Some(inner) = self.inner().take() {
            // SAFETY: live context, not used again; no callback runs after this returns.
            unsafe { (inner.api.free)(inner.context) };
        }
    }
}

/// Looks up GL functions: through EGL, and in the GL library for drivers whose EGL only knows
/// extensions.
struct Loader {
    egl: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    _egl: libloading::Library,
    gl: libloading::Library,
}

fn loader() -> Option<&'static Loader> {
    static LOADER: std::sync::OnceLock<Option<Loader>> = std::sync::OnceLock::new();
    LOADER
        .get_or_init(|| {
            let (egl, gl) = if cfg!(target_os = "android") {
                ("libEGL.so", "libGLESv3.so")
            } else {
                ("libEGL.so.1", "libGL.so.1")
            };
            // SAFETY: system libraries without preconditions; the signature is the one of EGL.
            unsafe {
                let egl = libloading::Library::new(egl).ok()?;
                let gl = libloading::Library::new(gl).ok()?;
                let get = *egl.get(b"eglGetProcAddress\0").ok()?;
                Some(Loader {
                    egl: get,
                    _egl: egl,
                    gl,
                })
            }
        })
        .as_ref()
}

unsafe extern "C" fn proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: `ctx` is the static loader, `name` a NUL-terminated string from mpv.
    let (loader, name) = unsafe { (&*ctx.cast::<Loader>(), CStr::from_ptr(name)) };
    // SAFETY: looking up a symbol; it is only handed back to mpv, which knows its type.
    let own = unsafe { loader.gl.get::<*mut c_void>(name.to_bytes_with_nul()) };
    match own {
        Ok(f) => *f,
        // SAFETY: as above.
        Err(_) => unsafe { (loader.egl)(name.as_ptr()) },
    }
}
