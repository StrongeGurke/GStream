//! What libmpv needs on Android: the Java VM, its own output drivers and the video surface.

use std::ffi::{c_int, c_void};

use crate::Player;

/// Set on top of the desktop options, so that only what differs is named here.
pub(crate) fn options() -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = vec![
        ("vo", "gpu".into()),
        ("gpu-context", "android".into()),
        ("opengl-es", "yes".into()),
        ("ao", "audiotrack,opensles".into()),
        // There is no font service to ask.
        ("sub-fonts-dir", "/system/fonts".into()),
        ("sub-font", "Roboto".into()),
    ];
    // The app collects the certificates of the system into this file, see `android.rs` there.
    if let Ok(file) = std::env::var("SSL_CERT_FILE") {
        out.push(("tls-ca-file", file));
        out.push(("tls-verify", "yes".into()));
    }
    out
}

/// FFmpeg reaches MediaCodec and AudioTrack through Java. Call once before the first player.
///
/// # Safety
/// `vm` must be the `JavaVM` of this process.
pub unsafe fn set_java_vm(vm: *mut c_void) -> Result<(), String> {
    type Set = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
    // SAFETY: loading FFmpeg runs no code with preconditions, and the signature is that of
    // av_jni_set_java_vm in libavcodec/jni.h.
    unsafe {
        let lib = libloading::Library::new("libavcodec.so").map_err(|e| e.to_string())?;
        let set = lib
            .get::<Set>(b"av_jni_set_java_vm\0")
            .map_err(|e| e.to_string())?;
        let rc = set(vm, std::ptr::null_mut());
        // Must stay loaded: it keeps the VM.
        std::mem::forget(lib);
        if rc < 0 {
            return Err(format!("FFmpeg refused the Java VM ({rc})"));
        }
    }
    Ok(())
}

impl Player {
    /// The activity made a new surface (`wid`), or took the old one away (0).
    pub fn attach(&self, wid: isize) {
        if wid == 0 {
            self.command(&["set", "vo", "null"]);
            self.command(&["set", "wid", "0"]);
        } else {
            self.command(&["set", "wid", &wid.to_string()]);
            self.command(&["set", "vo", "gpu"]);
        }
    }
}
