//! What only Android needs: the bridge to the activity and the start of the app inside of it.

pub mod bridge;

use std::io::Write;
use std::path::{Path, PathBuf};

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use winit::platform::android::activity::AndroidApp;

/// Where the system keeps its certificate authorities. Newer versions update them through the
/// Conscrypt module, older ones only have the second folder.
const CERTIFICATES: [&str; 2] = [
    "/apex/com.android.conscrypt/cacerts",
    "/system/etc/security/cacerts",
];

/// OpenSSL, rustls and mpv know nothing about Android's store, so its certificates are collected
/// into one file for all of them. Certificates a user added themselves are not included, as for
/// every app that doesn't ask for them.
fn collect_certificates(folders: &[&str], out: &Path) -> std::io::Result<usize> {
    let mut all = Vec::new();
    let mut found = 0;
    for folder in folders {
        let Ok(files) = std::fs::read_dir(folder) else {
            continue;
        };
        for f in files.flatten() {
            let text = std::fs::read(f.path())?;
            let text = String::from_utf8_lossy(&text);
            // The files carry a readable dump after the certificate itself.
            let Some(start) = text.find("-----BEGIN CERTIFICATE-----") else {
                continue;
            };
            let end_mark = "-----END CERTIFICATE-----";
            let Some(end) = text.find(end_mark) else {
                continue;
            };
            all.extend_from_slice(text[start..end + end_mark.len()].as_bytes());
            all.push(b'\n');
            found += 1;
        }
        // The first folder that has any is the current one.
        if found > 0 {
            break;
        }
    }
    std::fs::File::create(out)?.write_all(&all)?;
    Ok(found)
}

/// Points everything that asks the environment at the private folder of the app.
///
/// # Safety
/// No other thread of this process may read or write the environment at the same time, so call it
/// first thing in `android_main`.
unsafe fn prepare(data: &Path) {
    let dir = |name: &str| {
        let d = data.join(name);
        let _ = std::fs::create_dir_all(&d);
        d
    };
    let certificates: PathBuf = data.join("certificates.pem");
    match collect_certificates(&CERTIFICATES, &certificates) {
        Ok(0) | Err(_) => log::error!("no certificates of the system found"),
        Ok(n) => log::info!("{n} certificates of the system"),
    }
    // SAFETY: as this function asks of its caller.
    unsafe {
        std::env::set_var("APPDATA", dir("settings"));
        std::env::set_var("LOCALAPPDATA", dir("local"));
        std::env::set_var("HOME", data);
        std::env::set_var("TMPDIR", dir("tmp"));
        std::env::set_var("SSL_CERT_FILE", &certificates);
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    crate::start_log();
    let Some(data) = app.internal_data_path() else {
        log::error!("the app has no private folder");
        return;
    };
    // SAFETY: nothing else of this app runs yet.
    unsafe { prepare(&data) };
    if let Some(vm) = bridge::java_vm() {
        // SAFETY: the VM of this process.
        if let Err(e) = unsafe { gstream_player::set_java_vm(vm) } {
            log::warn!("video won't use the hardware: {e}");
        }
    }
    let cfg = crate::config::Config::load();
    crate::i18n::set(cfg.language);
    let mut options = eframe::NativeOptions {
        // Wherever nothing is painted, the video surface below shows.
        viewport: egui::ViewportBuilder::default()
            .with_title("GStream")
            .with_transparent(true),
        android_app: Some(app),
        ..Default::default()
    };
    if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
    let result = eframe::run_native(
        "GStream",
        options,
        Box::new(|cc| {
            bridge::set_context(&cc.egui_ctx);
            Ok(Box::new(crate::app::App::new(
                cc,
                std::ptr::null_mut(),
                cfg,
                None,
                None,
            )?))
        }),
    );
    if let Err(e) = &result {
        log::error!("{e}");
    }
    // The activity is gone; a later start must begin with a fresh process.
    std::process::exit(0);
}
