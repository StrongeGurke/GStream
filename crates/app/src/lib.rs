//! GStream, a native Jellyfin client.

mod ai;
mod analyzer;
#[cfg(target_os = "android")]
mod android;
mod app;
mod asking;
mod beyond;
mod book;
mod caps;
mod config;
mod cx;
mod desktop;
mod discord;
mod discover;
mod discovery;
#[cfg(debug_assertions)]
mod drive;
#[cfg(not(windows))]
mod droid;
mod finder;
mod hardware;
mod i18n;
mod images;
mod local;
mod lock;
mod people;
mod pet;
mod pins;
mod playback;
mod presence;
mod recovery;
mod resolve;
#[cfg_attr(not(windows), path = "portable/secrets.rs")]
mod secrets;
mod services;
mod session;
mod source;
#[cfg(not(windows))]
#[path = "portable/media.rs"]
mod souvlaki;
mod stupid;
mod sync;
#[cfg_attr(not(windows), path = "portable/system.rs")]
mod system;
mod task;
#[cfg_attr(not(windows), path = "portable/taskbar.rs")]
mod taskbar;
mod theme;
mod tor;
mod ui;
mod unlisted;
mod update;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub const MIN_SIZE: [f32; 2] = [760.0, 520.0];

/// The whole program, on every system but Android, which starts in `android.rs`.
pub fn main() -> eframe::Result {
    // Used by the uninstaller and `local::Copy::remove`.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().position(|a| a == name);
    if let Some(i) = has("--wait") {
        let pid = args.get(i + 1).and_then(|p| p.parse().ok());
        if !pid.is_some_and(system::wait_for_exit) {
            // Still running: whoever asked must not go on.
            std::process::exit(1);
        }
    }
    if has("--reset").is_some() {
        config::Config::reset();
    }
    if has("--wait").or(has("--reset")).is_some() {
        return Ok(());
    }
    if let Some(i) = has(update::HELPER) {
        if let Some(pid) = args.get(i + 1).and_then(|p| p.parse().ok()) {
            update::helper(pid);
        }
        return Ok(());
    }
    // A click in the menu of the taskbar button.
    let call = args.iter().find_map(|a| desktop::calls::Call::parse(a));
    if let Some(c) = &call
        && desktop::calls::hand_over(c)
    {
        return Ok(());
    }
    // How the update went that started this process.
    let updated = match (has(update::UPDATED), has(update::FAILED)) {
        (Some(_), _) => Some(true),
        (_, Some(_)) => Some(false),
        _ => None,
    };
    if updated.is_none() && !update::settle() {
        return Ok(());
    }
    start_log();
    let cfg = config::Config::load();
    // Before anything is said, for example that somebody has to sign in again.
    i18n::set(cfg.language);
    run(cfg, updated, call, eframe::NativeOptions::default())
}

/// Opens the window and stays until it is closed.
fn run(
    cfg: config::Config,
    updated: Option<bool>,
    call: Option<desktop::calls::Call>,
    mut options: eframe::NativeOptions,
) -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../../../assets/icon-256.png"))
        .map(|i| i.into_rgba8())
        .ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("GStream")
        .with_app_id("GStream")
        .with_inner_size([1360.0, 820.0])
        .with_min_inner_size(MIN_SIZE);
    // Windows composites the video's window below anyway; elsewhere the window itself has to say
    // that it can be seen through.
    if cfg!(not(windows)) {
        viewport = viewport.with_transparent(true);
    }
    if let Some(i) = icon {
        viewport = viewport.with_icon(egui::IconData {
            width: i.width(),
            height: i.height(),
            rgba: i.into_raw(),
        });
    }
    // For looking at the interface in other shapes, such as a phone's, without one.
    #[cfg(all(debug_assertions, target_os = "linux"))]
    if let Some((w, h)) = std::env::var("GSTREAM_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_inner_size([w, h]).with_min_inner_size([w, h]);
    }
    options.viewport = viewport;
    options.centered = true;
    // The UI is composited above the native video surface, see docs/decisions/0001-stack.md.
    #[cfg(windows)]
    {
        options.wgpu_options.present_above_child_windows = true;
    }
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // The other backends would only load more drivers.
        setup.instance_descriptor.backends = if cfg!(windows) {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::VULKAN | wgpu::Backends::GL
        };
        // Shaders as in a release: phones have no layers that would read the debug information, and
        // the emulator's Vulkan doesn't get along with it.
        #[cfg(target_os = "android")]
        {
            setup.instance_descriptor.flags = wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL;
        }
        // On laptops that is the GPU the display hangs on; drawing the UI is no work for it.
        setup.power_preference = wgpu::PowerPreference::LowPower;
        let base = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |a| wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..base(a)
        });
    }
    let result = eframe::run_native(
        "GStream",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            let hwnd = {
                let RawWindowHandle::Win32(w) = cc.window_handle()?.as_raw() else {
                    return Err("not a Windows window".into());
                };
                w.hwnd.get() as *mut std::ffi::c_void
            };
            // Only Windows has windows to talk about.
            #[cfg(not(windows))]
            let hwnd = std::ptr::null_mut();
            system::black_frame(hwnd);
            system::animate_window(hwnd, !cfg.reduce_motion);
            Ok(Box::new(app::App::new(cc, hwnd, cfg, updated, call)?))
        }),
    );
    if let Err(e) = &result {
        log::error!("{e}");
    }
    result
}

/// Release builds have no console, so messages go to a file that is replaced on every start.
fn start_log() {
    let mut b = env_logger::Builder::new();
    b.filter_level(log::LevelFilter::Warn)
        .filter_module("GStream", log::LevelFilter::Info);
    b.filter_module("gstream_api", log::LevelFilter::Info)
        .filter_module("gstream_player", log::LevelFilter::Info)
        .filter_module("gstream_tor", log::LevelFilter::Info);
    b.parse_default_env();
    if !cfg!(debug_assertions) {
        let path = config::log_path();
        let file = path.parent().map(std::fs::create_dir_all).and_then(|_| {
            // Appending keeps the file consistent when it is cleared while in use.
            let _ = std::fs::remove_file(&path);
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok()
        });
        if let Some(f) = file {
            b.target(env_logger::Target::Pipe(Box::new(f)));
        }
    }
    b.init();
    std::panic::set_hook(Box::new(|p| log::error!("{p}")));
}
