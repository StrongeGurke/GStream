//! Everything that is only true on Android: the start of the app, as in egui's
//! `examples/hello_android`, and the few things Rust has to ask Java for (`MainActivity.java`).

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use eframe::egui;
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use winit::platform::android::activity::AndroidApp;

use crate::droid::Device;

static APP: OnceLock<AndroidApp> = OnceLock::new();
/// To wake the interface when Java has something for it.
static UI: OnceLock<egui::Context> = OnceLock::new();
/// What the soft keyboard wrote since the last frame.
static TYPED: Mutex<Vec<egui::Event>> = Mutex::new(Vec::new());
/// Left, top, right, bottom of the system bars and the keyboard, in pixels.
static INSETS: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];
static FULLSCREEN: AtomicBool = AtomicBool::new(false);
static KEYBOARD: AtomicBool = AtomicBool::new(false);
static PICKED: Mutex<Option<Sender<String>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("GStream")
            .with_max_level(log::LevelFilter::Info),
    );
    std::panic::set_hook(Box::new(|p| log::error!("{p}")));
    let vm = app.vm_as_ptr();
    let _ = APP.set(app.clone());

    // SAFETY: the VM of this process.
    if !unsafe { gstream_player::set_java_vm(vm) } {
        log::warn!("FFmpeg didn't take the Java VM, video is decoded without MediaCodec");
    }
    // Before the first connection, and before the first player.
    if let Some(path) = call_string(jni_str!("certificates"), &[]) {
        use rustls_pki_types::pem::PemObject;
        match rustls_pki_types::CertificateDer::pem_file_iter(&path) {
            Ok(all) => gstream_api::net::set_system_roots(
                all.filter_map(Result::ok).map(|c| c.to_vec()).collect(),
            ),
            Err(e) => log::warn!("the certificates couldn't be read: {e}"),
        }
        gstream_player::set_ca_file(std::path::Path::new(&path));
    }

    let cfg = crate::config::Config::load();
    crate::i18n::set(cfg.language);
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(e) = crate::run(cfg, None, None, options) {
        log::error!("{e}");
    }
}

/// Called once the app has its context.
pub fn attach(ctx: &egui::Context) {
    let _ = UI.set(ctx.clone());
}

fn wake() {
    if let Some(ctx) = UI.get() {
        ctx.request_repaint();
    }
}

/// Adds what Android knows and winit doesn't pass on. Before every frame.
pub fn input(ctx: &egui::Context, raw: &mut egui::RawInput) {
    raw.events.append(&mut lock(&TYPED));
    for e in &mut raw.events {
        // The back gesture closes what Esc closes.
        if let egui::Event::Key { key, .. } = e
            && *key == egui::Key::BrowserBack
        {
            *key = egui::Key::Escape;
        }
    }
    let scale = ctx.pixels_per_point().max(0.1);
    let [left, top, right, bottom] =
        std::array::from_fn(|i| INSETS[i].load(Ordering::Relaxed) as f32 / scale);
    raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    }));
    let id = raw.viewport_id;
    if let Some(v) = raw.viewports.get_mut(&id) {
        v.fullscreen = Some(FULLSCREEN.load(Ordering::Relaxed));
    }
}

/// What egui asks of the system after a frame: the keyboard and the clipboard.
pub fn output(ctx: &egui::Context) {
    let typing = ctx.egui_wants_keyboard_input();
    // Back closes the keyboard without telling anybody: a tap into the field brings it again.
    let tapped = typing
        && (ctx.memory(|m| m.focused()))
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.clicked());
    if KEYBOARD.swap(typing, Ordering::Relaxed) != typing || tapped {
        call_void(
            jni_str!("setKeyboard"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(typing)],
        );
    }
    let copied = ctx.output(|o| {
        o.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
    });
    if let Some(text) = copied {
        with_env(|env, activity| {
            let text = env.new_string(&text)?;
            env.call_method(
                activity,
                jni_str!("copy"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&text)],
            )?;
            Ok(())
        });
    }
}

// --- Calls into Java ---

/// Runs `f` with the activity. Errors, and Java exceptions, end up in the log.
fn with_env<T>(f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    let app = APP.get()?;
    // SAFETY: the VM of this process.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<T> {
        // SAFETY: a global reference that android-activity keeps for as long as the app runs.
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        f(env, &activity)
    });
    result
        .inspect_err(|e| log::warn!("Android couldn't be asked: {e}"))
        .ok()
}

fn call_void(
    name: &'static jni::strings::JNIStr,
    sig: jni::signature::MethodSignature,
    args: &[JValue],
) {
    with_env(|env, activity| {
        env.call_method(activity, name, sig, args)?;
        Ok(())
    });
}

fn string_of(env: &mut Env, value: JObject) -> jni::errors::Result<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    let value = env.cast_local::<JString>(value)?;
    Ok(Some(value.try_to_string(env)?))
}

/// A method of the activity without or with one string, which returns a string or null.
fn call_string(name: &'static jni::strings::JNIStr, args: &[&str]) -> Option<String> {
    with_env(|env, activity| {
        let value = match args {
            [] => env
                .call_method(activity, name, jni_sig!("()Ljava/lang/String;"), &[])?
                .l()?,
            [a, ..] => {
                let a = env.new_string(a)?;
                env.call_method(
                    activity,
                    name,
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                    &[JValue::Object(&a)],
                )?
                .l()?
            }
        };
        string_of(env, value)
    })
    .flatten()
}

fn set_flag(name: &'static jni::strings::JNIStr, on: bool) {
    call_void(name, jni_sig!("(Z)V"), &[JValue::Bool(on)]);
}

pub fn set_fullscreen(on: bool) {
    FULLSCREEN.store(on, Ordering::Relaxed);
    set_flag(jni_str!("setFullscreen"), on);
}

pub fn keep_screen_on(on: bool) {
    set_flag(jni_str!("setKeepScreenOn"), on);
}

pub fn set_secure(on: bool) -> bool {
    set_flag(jni_str!("setSecure"), on);
    true
}

/// Back with nothing left to close.
pub fn leave() {
    call_void(jni_str!("leave"), jni_sig!("()V"), &[]);
}

pub fn device() -> Device {
    static DEVICE: OnceLock<Device> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            let facts = call_string(jni_str!("facts"), &[]).unwrap_or_default();
            let mut lines = facts.lines().map(str::to_owned);
            let mut next = || lines.next().unwrap_or_default();
            Device {
                language: next(),
                processor: next(),
                memory_bytes: next().parse().unwrap_or(0),
                on_battery: next() == "true",
                system: next(),
                model: next(),
                font_scale: next().parse().unwrap_or(1.0),
                animations: next() != "false",
            }
        })
        .clone()
}

/// `%APPDATA%` and `%LOCALAPPDATA%` become two folders only GStream can read.
pub fn dir(variable: &str) -> Option<PathBuf> {
    static FILES: OnceLock<Option<PathBuf>> = OnceLock::new();
    let files =
        FILES.get_or_init(|| call_string(jni_str!("folder"), &["files"]).map(PathBuf::from));
    let sub = match variable {
        "APPDATA" => "settings",
        _ => "local",
    };
    Some(files.as_ref()?.join(sub))
}

pub fn files_of_user(kind: &str) -> Option<PathBuf> {
    call_string(jni_str!("folder"), &[kind]).map(PathBuf::from)
}

/// Blocks until the picker closes, so not for the interface's thread.
pub fn pick_file(mime: &str) -> Option<PathBuf> {
    let (tx, rx) = channel();
    *lock(&PICKED) = Some(tx);
    with_env(|env, activity| {
        let mime = env.new_string(mime)?;
        env.call_method(
            activity,
            jni_str!("pickFile"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&mime)],
        )?;
        Ok(())
    })?;
    rx.recv().ok().filter(|p| !p.is_empty()).map(PathBuf::from)
}

pub fn secret_store(account: &str, secret: &str) -> bool {
    with_env(|env, activity| {
        let (account, secret) = (env.new_string(account)?, env.new_string(secret)?);
        env.call_method(
            activity,
            jni_str!("secretStore"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Z"),
            &[JValue::Object(&account), JValue::Object(&secret)],
        )?
        .z()
    })
    .unwrap_or(false)
}

pub fn secret_load(account: &str) -> Option<String> {
    call_string(jni_str!("secretLoad"), &[account])
}

pub fn secret_delete(account: &str) {
    with_env(|env, activity| {
        let account = env.new_string(account)?;
        env.call_method(
            activity,
            jni_str!("secretDelete"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&account)],
        )?;
        Ok(())
    });
}

pub fn secret_clear() {
    call_void(jni_str!("secretClear"), jni_sig!("()V"), &[]);
}

/// Video formats the hardware decodes, with whether 4K too.
pub fn codecs() -> Vec<(&'static str, bool)> {
    let lines = call_string(jni_str!("decoders"), &[]).unwrap_or_default();
    lines
        .lines()
        .filter_map(|l| {
            let (name, size) = l.rsplit_once(' ')?;
            let known = ["H.264", "HEVC", "VP9", "AV1", "MPEG-2"];
            let name = known.into_iter().find(|k| *k == name)?;
            Some((name, size == "uhd"))
        })
        .collect()
}

/// A PDF open in Android's renderer. Closed when the last copy goes.
#[derive(Clone)]
pub struct PdfDocument(Arc<Pdf>);

struct Pdf {
    id: i32,
    file: PathBuf,
}

impl Drop for Pdf {
    fn drop(&mut self) {
        call_void(
            jni_str!("pdfClose"),
            jni_sig!("(I)V"),
            &[JValue::Int(self.id)],
        );
        let _ = std::fs::remove_file(&self.file);
    }
}

impl PdfDocument {
    /// The document, its number of pages and the shape of the first one.
    pub fn open(data: &[u8]) -> Option<(Self, usize, f32)> {
        static NUMBER: AtomicI32 = AtomicI32::new(0);
        let n = NUMBER.fetch_add(1, Ordering::Relaxed);
        // The renderer wants a file.
        let file = dir("LOCALAPPDATA")?.join(format!("book-{n}.pdf"));
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::write(&file, data).ok()?;
        let answer = call_string(jni_str!("pdfOpen"), &[file.to_str()?]);
        let mut parts = answer.as_deref().unwrap_or_default().split(' ');
        let id = parts.next().and_then(|p| p.parse().ok());
        let pages = parts.next().and_then(|p| p.parse().ok());
        let shape = parts.next().and_then(|p| p.parse().ok());
        match (id, pages, shape) {
            (Some(id), Some(pages), Some(shape)) => {
                Some((Self(Arc::new(Pdf { id, file })), pages, shape))
            }
            _ => {
                let _ = std::fs::remove_file(&file);
                None
            }
        }
    }

    /// A page as PNG, in the given width.
    pub fn draw(&self, page: u32, width: u32) -> Option<Vec<u8>> {
        with_env(|env, activity| {
            let args = [
                JValue::Int(self.0.id),
                JValue::Int(page as i32),
                JValue::Int(width as i32),
            ];
            let png = env
                .call_method(activity, jni_str!("pdfPage"), jni_sig!("(III)[B"), &args)?
                .l()?;
            if png.is_null() {
                return Ok(None);
            }
            let png = env.cast_local::<JByteArray>(png)?;
            env.convert_byte_array(&png).map(Some)
        })
        .flatten()
    }
}

// --- Calls from Java, see MainActivity ---

fn key(key: egui::Key) {
    let mut typed = lock(&TYPED);
    for pressed in [true, false] {
        typed.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
}

fn read(env: &mut EnvUnowned, text: &JString) -> Option<String> {
    env.with_env(|env| text.try_to_string(env))
        .into_outcome()
        .into_option()
}

trait IntoOption<T> {
    fn into_option(self) -> Option<T>;
}

impl<T, E> IntoOption<T> for jni::Outcome<T, E> {
    fn into_option(self) -> Option<T> {
        match self {
            jni::Outcome::Ok(t) => Some(t),
            _ => None,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_gstream_android_MainActivity_onText<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    text: JString<'local>,
) {
    if let Some(text) = read(&mut env, &text) {
        // Keys like Enter arrive on their own.
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if !text.is_empty() {
            lock(&TYPED).push(egui::Event::Text(text));
            wake();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_gstream_android_MainActivity_onKey(
    _: *mut c_void,
    _: *mut c_void,
    code: i32,
) {
    key(match code {
        0 => egui::Key::Backspace,
        1 => egui::Key::Enter,
        _ => egui::Key::Delete,
    });
    wake();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_gstream_android_MainActivity_onInsets(
    _: *mut c_void,
    _: *mut c_void,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) {
    // Every frame of a moving keyboard reports, so not for the everyday log.
    log::debug!("insets: left {left}, top {top}, right {right}, bottom {bottom} px");
    for (slot, value) in INSETS.iter().zip([left, top, right, bottom]) {
        slot.store(value, Ordering::Relaxed);
    }
    wake();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_gstream_android_MainActivity_onLeft(
    _: *mut c_void,
    _: *mut c_void,
) {
    // Nothing is drawn from here on, so playback stops now and not with the next frame.
    gstream_player::pause_all();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_gstream_android_MainActivity_onPicked<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    path: JString<'local>,
) {
    let path = read(&mut env, &path).unwrap_or_default();
    if let Some(tx) = lock(&PICKED).take() {
        let _ = tx.send(path);
    }
}
