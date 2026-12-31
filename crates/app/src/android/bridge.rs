//! The one way between Rust and the activity: a single static method to call into Java, and three
//! native methods Java calls. See `android/app/src/main/java/.../Bridge.java`.
//!
//! The names of the operations are the ones of the `switch` there.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, PoisonError};

use eframe::egui;
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::refs::Global;
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};

struct Java {
    vm: JavaVM,
    /// Found by Java itself: native threads can't look up classes of the app.
    bridge: Global<JClass<'static>>,
}

static JAVA: OnceLock<Java> = OnceLock::new();
/// What the activity reports, as kind and text, until the next frame takes it.
static EVENTS: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());
static WAKE: OnceLock<egui::Context> = OnceLock::new();
/// The global references behind the video surface: the current one, and the one before it, which
/// mpv may still hold until the next frame told it about the change.
type Surfaces = [Option<Global<JObject<'static>>>; 2];
static SURFACES: Mutex<Surfaces> = Mutex::new([None, None]);

/// From now on events repaint the UI.
pub fn set_context(ctx: &egui::Context) {
    let _ = WAKE.set(ctx.clone());
}

pub fn take_events() -> Vec<(String, String)> {
    EVENTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .drain(..)
        .collect()
}

pub fn java_vm() -> Option<*mut std::ffi::c_void> {
    JAVA.get().map(|j| j.vm.get_raw().cast())
}

/// Runs `op` in Java. `None` if Java has nothing to say or failed, which it logs itself.
pub fn call(op: &str, arg: &str, data: &[u8]) -> Option<Vec<u8>> {
    let java = JAVA.get()?;
    let out =
        java.vm
            .attach_current_thread(|env: &mut Env| -> jni::errors::Result<Option<Vec<u8>>> {
                let op = env.new_string(op)?;
                let arg = env.new_string(arg)?;
                let data = env.byte_array_from_slice(data)?;
                let out = env
                    .call_static_method(
                        &java.bridge,
                        jni_str!("call"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;[B)[B"),
                        &[
                            JValue::Object(&op),
                            JValue::Object(&arg),
                            JValue::Object(&data),
                        ],
                    )?
                    .l()?;
                if out.is_null() {
                    return Ok(None);
                }
                let out = env.cast_local::<JByteArray>(out)?;
                Ok(Some(env.convert_byte_array(&out)?))
            });
    match out {
        Ok(out) => out,
        Err(e) => {
            log::warn!("Java call failed: {e}");
            None
        }
    }
}

/// Like `call`, for answers in words.
pub fn text(op: &str, arg: &str) -> Option<String> {
    String::from_utf8(call(op, arg, &[])?).ok()
}

/// Like `call`, for what has no answer.
pub fn tell(op: &str, arg: &str) {
    call(op, arg, &[]);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_strongegurke_gstream_Bridge_init<'local>(
    mut env: EnvUnowned<'local>,
    class: JClass<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        let java = Java {
            vm: env.get_java_vm()?,
            bridge: env.new_global_ref(&class)?,
        };
        let _ = JAVA.set(java);
        Ok(())
    })
    .resolve::<jni::errors::LogErrorAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_strongegurke_gstream_Bridge_event<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    kind: JString<'local>,
    text: JString<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        let event = (kind.try_to_string(env)?, text.try_to_string(env)?);
        EVENTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(event);
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint();
        }
        Ok(())
    })
    .resolve::<jni::errors::LogErrorAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_strongegurke_gstream_Bridge_surface<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    surface: JObject<'local>,
) {
    env.with_env(|env| -> jni::errors::Result<()> {
        let new = if surface.is_null() {
            None
        } else {
            Some(env.new_global_ref(&surface)?)
        };
        let mut kept = SURFACES.lock().unwrap_or_else(PoisonError::into_inner);
        let raw = new.as_ref().map_or(0, |g| g.as_raw() as isize);
        gstream_player::host::set_surface(raw);
        kept.swap(0, 1);
        kept[0] = new;
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint();
        }
        Ok(())
    })
    .resolve::<jni::errors::LogErrorAndDefault>();
}
