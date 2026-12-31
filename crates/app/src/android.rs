//! GStream on Android: the entry point of the library and the way to `GStreamActivity.java`.
//!
//! The activity owns what only Java can reach: the view the video is shown in, the soft keyboard,
//! the Keystore and the pickers. Everything else is the same code as on Windows.

use std::ffi::{c_char, c_int};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use android_activity::AndroidApp;
use eframe::egui::{self, Event, Key, Modifiers};
use gstream_player::host::{View, set_view};
use jni::objects::{GlobalRef, JByteArray, JObject, JObjectArray, JString, JValue, JValueOwned};
use jni::sys::{jint, jobject};
use jni::{JNIEnv, JavaVM};

use crate::droid::Device;

struct Java {
    vm: JavaVM,
    activity: GlobalRef,
}

static JAVA: OnceLock<Java> = OnceLock::new();
static FILES: OnceLock<PathBuf> = OnceLock::new();
static EXTERNAL: OnceLock<PathBuf> = OnceLock::new();

/// Calls a method of the activity. `None` if Java threw, which is logged and cleared.
fn call<T>(
    name: &str,
    signature: &str,
    args: impl for<'a> FnOnce(&mut JNIEnv<'a>) -> jni::errors::Result<Vec<JObject<'a>>>,
    then: impl for<'a> FnOnce(&mut JNIEnv<'a>, JValueOwned<'a>) -> jni::errors::Result<T>,
) -> Option<T> {
    let java = JAVA.get()?;
    let mut env = java.vm.attach_current_thread_permanently().ok()?;
    let result = env.with_local_frame(16, |env| {
        let objects = args(env)?;
        let values: Vec<JValue> = objects.iter().map(JValue::Object).collect();
        let value = env.call_method(&java.activity, name, signature, &values)?;
        then(env, value)
    });
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result
        .inspect_err(|e| log::warn!("{name} failed: {e}"))
        .ok()
}

/// The same for methods that only take numbers and switches.
fn tell(name: &str, signature: &str, args: &[JValue]) {
    let Some(java) = JAVA.get() else { return };
    let Ok(mut env) = java.vm.attach_current_thread_permanently() else {
        return;
    };
    if let Err(e) = env.call_method(&java.activity, name, signature, args) {
        log::warn!("{name} failed: {e}");
        let _ = env.exception_clear();
    }
}

fn text(env: &mut JNIEnv, value: JValueOwned) -> jni::errors::Result<Option<String>> {
    let object = value.l()?;
    if object.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(object))?.into()))
}

fn strings<'a>(env: &mut JNIEnv<'a>, all: &[&str]) -> jni::errors::Result<Vec<JObject<'a>>> {
    all.iter()
        .map(|s| env.new_string(s).map(JObject::from))
        .collect()
}

fn ask_text(name: &str, args: &[&str]) -> Option<String> {
    let signature = format!(
        "({})Ljava/lang/String;",
        "Ljava/lang/String;".repeat(args.len())
    );
    call(name, &signature, |env| strings(env, args), text).flatten()
}

fn ask_flag(name: &str, args: &[&str]) -> bool {
    let signature = format!("({})Z", "Ljava/lang/String;".repeat(args.len()));
    call(name, &signature, |env| strings(env, args), |_, v| v.z()).unwrap_or(false)
}

// --- What `droid.rs` offers to the app ---

pub fn device() -> Device {
    static DEVICE: OnceLock<Device> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            let lines = ask_text("deviceInfo", &[]).unwrap_or_default();
            let mut lines = lines.lines();
            let mut next = || lines.next().unwrap_or_default().to_owned();
            Device {
                language: next(),
                processor: next(),
                memory_bytes: next().parse().unwrap_or(0),
                on_battery: next() == "1",
                system: next(),
                model: next(),
                font_scale: next().parse().unwrap_or(1.0),
                animations: next() != "0",
            }
        })
        .clone()
}

/// `%APPDATA%` and `%LOCALAPPDATA%` become two folders only GStream can read.
pub fn dir(variable: &str) -> Option<PathBuf> {
    let name = match variable {
        "APPDATA" => "settings",
        _ => "data",
    };
    Some(FILES.get()?.join(name))
}

/// Folders a file manager or a PC can reach, without any permission.
pub fn files_of_user(kind: &str) -> Option<PathBuf> {
    let dir = EXTERNAL.get()?.join(kind);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn secret_store(account: &str, secret: &str) -> bool {
    ask_flag("secretStore", &[account, secret])
}

pub fn secret_load(account: &str) -> Option<String> {
    ask_text("secretLoad", &[account])
}

pub fn secret_delete(account: &str) {
    ask_flag("secretDelete", &[account]);
}

pub fn secret_clear() {
    ask_flag("secretClear", &[]);
}

pub fn set_secure(on: bool) -> bool {
    tell("setSecure", "(Z)V", &[JValue::from(on)]);
    true
}

pub fn keep_screen_on(on: bool) {
    tell("keepScreenOn", "(Z)V", &[JValue::from(on)]);
}

pub fn set_fullscreen(on: bool) {
    FULLSCREEN.store(on, std::sync::atomic::Ordering::Relaxed);
    tell("setFullscreen", "(Z)V", &[JValue::from(on)]);
}

pub fn enter_picture_in_picture() -> bool {
    call("enterPip", "()Z", |_| Ok(Vec::new()), |_, v| v.z()).unwrap_or(false)
}

pub fn codecs() -> Vec<(&'static str, bool)> {
    let found = ask_text("codecs", &[]).unwrap_or_default();
    [
        "H.264",
        "HEVC",
        "HEVC 10-bit",
        "VP9",
        "VP9 10-bit",
        "AV1",
        "AV1 10-bit",
        "MPEG-2",
    ]
    .into_iter()
    .filter_map(|name| {
        let line = found.lines().find(|l| l.split('=').next() == Some(name))?;
        Some((name, line.ends_with("=4k")))
    })
    .collect()
}

/// Opens the system's picker and waits. The chosen file is copied into the cache, as the rest of
/// the app works with paths.
pub fn pick_file(mime: &str) -> Option<PathBuf> {
    let (tx, rx) = channel();
    *lock(&PICKED) = Some(tx);
    let started = call(
        "pickFile",
        "(Ljava/lang/String;)Z",
        |env| strings(env, &[mime]),
        |_, v| v.z(),
    );
    if started != Some(true) {
        return None;
    }
    rx.recv().ok().flatten()
}

static PICKED: Mutex<Option<Sender<Option<PathBuf>>>> = Mutex::new(None);

fn integer<'a>(env: &mut JNIEnv<'a>, n: u32) -> jni::errors::Result<JObject<'a>> {
    env.new_object("java/lang/Integer", "(I)V", &[JValue::Int(n as jint)])
}

/// Android's `PdfRenderer` reads from a file, so the document is kept in the cache while open.
#[derive(Clone)]
pub struct PdfDocument(std::sync::Arc<PdfFile>);

struct PdfFile(String);

impl Drop for PdfFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl PdfDocument {
    pub fn open(data: &[u8]) -> Option<(Self, usize, f32)> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = FILES
            .get()?
            .join(format!("book-{}-{n}.pdf", std::process::id()));
        std::fs::write(&path, data).ok()?;
        let file = PdfFile(path.to_str()?.to_owned());
        let info = ask_text("pdfInfo", &[&file.0])?;
        let mut words = info.split(' ');
        let pages = words.next()?.parse().ok()?;
        let width: f32 = words.next()?.parse().ok()?;
        let height: f32 = words.next()?.parse().ok()?;
        Some((
            Self(std::sync::Arc::new(file)),
            pages,
            width / height.max(1.0),
        ))
    }

    pub fn draw(&self, page: u32, width: u32) -> Option<Vec<u8>> {
        call(
            "pdfPage",
            "(Ljava/lang/String;II)[B",
            |env| {
                let path = env.new_string(&self.0.0)?.into();
                Ok(vec![path, integer(env, page)?, integer(env, width)?])
            },
            |env, v| {
                let bytes = v.l()?;
                if bytes.is_null() {
                    return Ok(None);
                }
                env.convert_byte_array(JByteArray::from(bytes)).map(Some)
            },
        )
        .flatten()
    }
}

// --- What Java tells ---

enum Input {
    Text(String),
    /// Characters before the cursor to take away.
    Delete(usize),
    Key(Key),
}

static INPUT: Mutex<Vec<Input>> = Mutex::new(Vec::new());
/// Left, top, right and bottom of what system bars, cutouts and the keyboard cover, in pixels.
static INSETS: Mutex<[i32; 4]> = Mutex::new([0; 4]);
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
static FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LEFT_PIP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static KEYBOARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The user closed the keyboard while a field still wanted it.
static DISMISSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SURFACE: Mutex<Option<GlobalRef>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wake() {
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

pub fn left_picture_in_picture() -> bool {
    LEFT_PIP.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// After each frame: whether the keyboard should be there, and what was copied.
fn after_frame(ctx: &egui::Context) {
    let wanted = ctx.egui_wants_keyboard_input();
    if KEYBOARD.swap(wanted, std::sync::atomic::Ordering::Relaxed) != wanted {
        tell("showKeyboard", "(Z)V", &[JValue::from(wanted)]);
    }
    // eframe has no clipboard on Android: what the app copies goes to the system from here.
    let copied = ctx.output(|o| {
        o.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
    });
    if let Some(t) = copied {
        ask_flag("setClipboard", &[&t]);
    }
}

/// Before each frame: what came from the keyboard, what "back" means, and how much of the window is
/// covered. `at_the_start` says that there is nothing to go back to.
pub fn input(ctx: &egui::Context, raw: &mut egui::RawInput, at_the_start: bool) {
    use std::sync::atomic::Ordering::Relaxed;

    if CONTEXT.set(ctx.clone()).is_ok() {
        ctx.on_end_pass("android", std::sync::Arc::new(|ui| after_frame(ui.ctx())));
    }
    let key = |key, pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    // The rest of the app knows it as Escape.
    raw.events.retain_mut(|e| {
        let Event::Key { key, pressed, .. } = e else {
            return true;
        };
        if *key != Key::BrowserBack {
            return true;
        }
        if at_the_start {
            if *pressed {
                tell("leave", "()V", &[]);
            }
            return false;
        }
        *key = Key::Escape;
        true
    });
    if DISMISSED.swap(false, Relaxed) {
        // Else the next touch of the same field wouldn't bring the keyboard back.
        ctx.memory_mut(egui::Memory::stop_text_input);
    }
    for input in lock(&INPUT).drain(..) {
        match input {
            Input::Text(t) => raw.events.push(Event::Text(t)),
            Input::Delete(n) => {
                for _ in 0..n {
                    raw.events.push(key(Key::Backspace, true));
                    raw.events.push(key(Key::Backspace, false));
                }
            }
            Input::Key(k) => {
                raw.events.push(key(k, true));
                raw.events.push(key(k, false));
            }
        }
    }

    if let Some(view) = raw.viewports.get_mut(&raw.viewport_id) {
        view.fullscreen = Some(FULLSCREEN.load(Relaxed));
    }
    let scale = raw
        .viewports
        .get(&raw.viewport_id)
        .and_then(|v| v.native_pixels_per_point)
        .unwrap_or(1.0)
        * ctx.zoom_factor();
    let [left, top, right, bottom] = lock(&INSETS).map(|px| px as f32 / scale);
    if let Some(screen) = &mut raw.screen_rect {
        screen.min += egui::vec2(left, top);
        screen.max -= egui::vec2(right, bottom);
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeText<'a>(
    mut env: JNIEnv<'a>,
    _activity: JObject<'a>,
    text: JString<'a>,
) {
    if let Ok(t) = env.get_string(&text) {
        lock(&INPUT).push(Input::Text(t.into()));
        wake();
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeDelete(
    _env: JNIEnv,
    _activity: JObject,
    count: jint,
) {
    lock(&INPUT).push(Input::Delete(count.clamp(0, 1000) as usize));
    wake();
}

/// `code` 1 is Enter, 2 is Backspace.
#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeKey(
    _env: JNIEnv,
    _activity: JObject,
    code: jint,
) {
    let key = match code {
        1 => Key::Enter,
        2 => Key::Backspace,
        _ => return,
    };
    lock(&INPUT).push(Input::Key(key));
    wake();
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeKeyboardDismissed(
    _env: JNIEnv,
    _activity: JObject,
) {
    DISMISSED.store(true, std::sync::atomic::Ordering::Relaxed);
    wake();
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeInsets(
    _env: JNIEnv,
    _activity: JObject,
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
) {
    *lock(&INSETS) = [left, top, right, bottom];
    wake();
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeSurface(
    env: JNIEnv,
    _activity: JObject,
    surface: jobject,
) {
    // SAFETY: a local reference Java hands to this call, or null.
    let surface = unsafe { JObject::from_raw(surface) };
    let new = (!surface.is_null())
        .then(|| env.new_global_ref(&surface).ok())
        .flatten();
    let wid = new.as_ref().map_or(0, |s| s.as_raw() as isize);
    let mut held = lock(&SURFACE);
    // The engine lets go of the old one before its reference is dropped.
    gstream_player::set_surface(wid);
    *held = new;
    wake();
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeSurfaceSize(
    _env: JNIEnv,
    _activity: JObject,
    width: jint,
    height: jint,
) {
    gstream_player::set_surface_size(width, height);
}

/// The activity isn't visible any more, or is closing.
#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeStopped(
    _env: JNIEnv,
    _activity: JObject,
) {
    gstream_player::pause_all();
    wake();
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativeLeftPip(
    _env: JNIEnv,
    _activity: JObject,
) {
    LEFT_PIP.store(true, std::sync::atomic::Ordering::Relaxed);
    wake();
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_gstream_android_GStreamActivity_nativePicked<'a>(
    mut env: JNIEnv<'a>,
    _activity: JObject<'a>,
    path: JString<'a>,
) {
    let path = (!path.is_null())
        .then(|| {
            env.get_string(&path)
                .ok()
                .map(|s| PathBuf::from(String::from(s)))
        })
        .flatten();
    if let Some(tx) = lock(&PICKED).take() {
        let _ = tx.send(path);
    }
}

// --- Start ---

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// Messages go to logcat. They never hold tokens or passwords, as on Windows.
struct Logcat;

impl log::Log for Logcat {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }

    fn log(&self, r: &log::Record) {
        // Libraries only say something when it matters.
        if !self.enabled(r.metadata())
            || (r.level() > log::Level::Warn && !r.target().starts_with("gstream"))
        {
            return;
        }
        let priority = match r.level() {
            log::Level::Error => 6,
            log::Level::Warn => 5,
            _ => 4,
        };
        let line = format!("{}: {}", r.target(), r.args()).replace('\0', "");
        let line = std::ffi::CString::new(line).unwrap_or_default();
        // SAFETY: two NUL-terminated strings.
        unsafe { __android_log_write(priority, c"GStream".as_ptr(), line.as_ptr()) };
    }

    fn flush(&self) {}
}

fn connect(app: &AndroidApp) -> jni::errors::Result<Java> {
    // SAFETY: both pointers come from android-activity and live as long as the process.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let activity = {
        let env = vm.attach_current_thread_permanently()?;
        // SAFETY: the activity of this app.
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        env.new_global_ref(activity)?
    };
    Ok(Java { vm, activity })
}

/// The certificate authorities of the system, those the user added included.
fn certificates(pem: &std::path::Path) -> Vec<Vec<u8>> {
    let Some(path) = pem.to_str() else {
        return Vec::new();
    };
    call(
        "certificates",
        "(Ljava/lang/String;)[[B",
        |env| strings(env, &[path]),
        |env, v| {
            let all = JObjectArray::from(v.l()?);
            let mut out = Vec::new();
            for i in 0..env.get_array_length(&all)? {
                let one = JByteArray::from(env.get_object_array_element(&all, i)?);
                out.push(env.convert_byte_array(&one)?);
                env.delete_local_ref(one)?;
            }
            Ok(out)
        },
    )
    .unwrap_or_default()
}

fn prepare(app: &AndroidApp) {
    let _ = log::set_logger(&Logcat);
    log::set_max_level(log::LevelFilter::Info);
    std::panic::set_hook(Box::new(|p| log::error!("{p}")));
    match connect(app) {
        Ok(java) => {
            let _ = JAVA.set(java);
        }
        Err(e) => log::error!("no way to Java: {e}"),
    }
    if let Some(files) = app.internal_data_path() {
        let _ = std::fs::create_dir_all(&files);
        let pem = files.join("authorities.pem");
        // Beside the start: Android takes its time to list them, and until this function is over
        // the whole activity stands still.
        std::thread::spawn({
            let pem = pem.clone();
            move || gstream_api::net::set_system_roots(certificates(&pem))
        });
        gstream_player::set_ca_file(&pem);
        let _ = FILES.set(files);
    }
    if let Some(external) = app.external_data_path() {
        let _ = EXTERNAL.set(external);
    }
    // SAFETY: the VM of this process.
    if !unsafe { gstream_player::set_java_vm(app.vm_as_ptr()) } {
        log::warn!("FFmpeg got no Java, so no hardware decoding");
    }
    set_view(View {
        place: |x, y, w, h| {
            let args = [x, y, w, h].map(JValue::Int);
            tell("videoPlace", "(IIII)V", &args);
        },
        visible: |on| tell("videoVisible", "(Z)V", &[JValue::from(on)]),
    });
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    prepare(&app);
    let cfg = crate::config::Config::load();
    crate::i18n::set(cfg.language);
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(e) = crate::run(cfg, None, None, options) {
        log::error!("{e}");
    }
    // Returning finishes the activity, which ends the process in `onDestroy`. Never `exit` here: it
    // tears down what the Java threads still use, and they abort.
}
