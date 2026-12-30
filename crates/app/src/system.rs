//! Small pieces of Windows integration.

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

use eframe::egui_wgpu::RenderState;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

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

/// Asks Windows to run the process at its most efficient, slower clock speed ("EcoQoS").
pub fn efficiency(on: bool) {
    use std::sync::atomic::AtomicBool;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        ProcessPowerThrottling, SetProcessInformation,
    };
    static CURRENT: AtomicBool = AtomicBool::new(false);
    if CURRENT.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        // Control mask 0 hands the decision back to Windows.
        ControlMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
        StateMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: the struct matches the information class and its size.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        )
    };
}

/// Time of day in seconds since midnight, as the clock of Windows shows it.
pub fn time_of_day() -> u32 {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: fills the structure it is given, which is all of its output.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    u32::from(t.wHour) * 3600 + u32::from(t.wMinute) * 60 + u32::from(t.wSecond)
}

/// Language of the Windows interface, like `de-DE`.
pub fn language() -> String {
    use windows_sys::Win32::Globalization::{
        GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES,
    };
    static FOUND: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut name = [0u16; 85];
            // SAFETY: the buffer has the documented maximum length, and its size is passed along.
            let len = unsafe {
                LCIDToLocaleName(
                    u32::from(GetUserDefaultUILanguage()),
                    name.as_mut_ptr(),
                    name.len() as i32,
                    LOCALE_ALLOW_NEUTRAL_NAMES,
                )
            };
            String::from_utf16_lossy(&name[..(len.max(1) - 1) as usize])
        })
        .clone()
}

/// Processor name, logical processors, memory in GB and whether it runs on battery.
pub fn machine() -> (String, usize, f32, bool) {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: both structs are valid for writes and the length field is set.
    unsafe {
        GlobalMemoryStatusEx(&raw mut memory);
        GetSystemPowerStatus(&raw mut power);
    }
    (
        registry_string(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .unwrap_or_else(|| "Unknown processor".into()),
        std::thread::available_parallelism().map_or(1, usize::from),
        memory.ullTotalPhys as f32 / (1u64 << 30) as f32,
        power.ACLineStatus == 0,
    )
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Reads a text value below HKEY_LOCAL_MACHINE.
fn registry_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let (key, name) = (wide(key), wide(name));
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: NUL-terminated names, `size` is the buffer's size in bytes.
    let rc = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    (rc == 0).then(|| String::from_utf16_lossy(&buffer[..end]).trim().to_owned())
}

/// Width, height and refresh rate of a screen like `\\.\DISPLAY1`.
pub fn screen_mode(device: &[u16; 32]) -> (u32, u32, u32) {
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    };
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: the name comes NUL-terminated from DXGI and `dmSize` is set.
    unsafe { EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &raw mut mode) };
    (mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency)
}

/// Changes the version in the list of installed programs, if the entry belongs to this folder.
pub fn set_installed_version(home: &std::path::Path, version: &str) {
    // `AppId` of installer/gstream.iss.
    const APP: &str = "{6B0E7C1B-6F0B-4C43-9C41-0B8D3C3D7A52}_is1";
    let list = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    rename_installed(&format!(r"{list}\{APP}"), home, version);
}

fn rename_installed(key: &str, home: &std::path::Path, version: &str) {
    use windows_sys::Win32::System::Registry::{REG_SZ, RegSetKeyValueW};
    let Some(folder) = registry_string(HKEY_CURRENT_USER, key, "InstallLocation") else {
        return;
    };
    let same = |p: &std::path::Path| std::fs::canonicalize(p).ok();
    let place = same(std::path::Path::new(&folder));
    if place.is_none() || place != same(home) {
        return;
    }
    let key = wide(key);
    for (name, value) in [
        ("DisplayVersion", version.to_owned()),
        ("DisplayName", format!("GStream {version}")),
    ] {
        let value = wide(&value);
        // SAFETY: NUL-terminated names, and the value is as long as stated.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                wide(name).as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                size_of_val(&value[..]) as u32,
            )
        };
    }
}

/// For diagnostics, like `Windows 11 Pro, build 26100`.
pub fn windows_version() -> String {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let get = |name| registry_string(HKEY_LOCAL_MACHINE, KEY, name).unwrap_or_default();
    let build = get("CurrentBuild");
    // Microsoft never updated the product name in the registry.
    let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        get("ProductName").replace("Windows 10", "Windows 11")
    } else {
        get("ProductName")
    };
    format!("{name}, build {build}")
}

/// The user's download folder, wherever they moved it.
pub fn downloads() -> Option<std::path::PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
}

pub fn pictures() -> Option<std::path::PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Pictures)
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: on success `path` is a NUL-terminated string that we copy and then free.
    unsafe {
        let rc = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &raw mut path);
        let out = (rc == 0 && !path.is_null()).then(|| {
            let len = (0..).take_while(|i| *path.add(*i) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, len)).into()
        });
        CoTaskMemFree(path.cast());
        out
    }
}

/// Waits for another process to end. Returns false if it is still there after 30 seconds.
pub fn wait_for_exit(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: the handle is checked and closed; a missing process yields null.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return true;
        }
        let rc = WaitForSingleObject(process, 30_000);
        CloseHandle(process);
        rc != WAIT_TIMEOUT
    }
}

/// Whether animations are switched on in the accessibility settings of Windows.
pub fn animations() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut on = 1i32;
    // SAFETY: this query writes one BOOL.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

/// Whether Windows animates opening, closing and minimizing our window.
pub fn animate_window(hwnd: *mut c_void, on: bool) {
    const TRANSITIONS_FORCEDISABLED: u32 = 3;
    let off = i32::from(!on);
    // SAFETY: valid window handle; the attribute is a BOOL.
    unsafe { DwmSetWindowAttribute(hwnd, TRANSITIONS_FORCEDISABLED, (&raw const off).cast(), 4) };
}

/// Hides the window with Windows' own closing animation.
pub fn hide_window(hwnd: *mut c_void) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    // SAFETY: our own window, called on its thread.
    unsafe { ShowWindow(hwnd, SW_HIDE) };
}

/// Text size from the accessibility settings of Windows, 1 to 2.25.
pub fn text_scale() -> f32 {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let (key, name) = (
        wide(r"Software\Microsoft\Accessibility"),
        wide("TextScaleFactor"),
    );
    let (mut percent, mut size) = (100u32, 4u32);
    // SAFETY: NUL-terminated names and a buffer of the size of a DWORD.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut percent).cast(),
            &raw mut size,
        )
    };
    percent.clamp(100, 225) as f32 / 100.0
}

/// Our window, which dialogs of Windows belong to.
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

pub fn set_window(hwnd: *mut c_void) {
    WINDOW.store(hwnd, Ordering::Relaxed);
}

/// Keeps the window out of screenshots, recordings and screen sharing.
pub fn hide_from_capture(on: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    let hwnd = WINDOW.load(Ordering::Relaxed);
    let affinity = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    // SAFETY: a window of this process.
    !hwnd.is_null() && unsafe { SetWindowDisplayAffinity(hwnd, affinity) } != 0
}

/// Lets the user pick a picture. Blocks until the dialog closes, so not for the UI thread.
pub fn pick_picture() -> Option<std::path::PathBuf> {
    pick("Pictures", "*.jpg;*.jpeg;*.png;*.webp")
}

/// The same for a pet pack.
pub fn pick_pack() -> Option<std::path::PathBuf> {
    pick("GStream pet packs", "*.gspet;*.zip")
}

fn pick(what: &str, patterns: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    // Pairs of name and pattern, ended by an empty string.
    let filter: Vec<u16> = format!("{what}\0{patterns}\0\0").encode_utf16().collect();
    let mut file = [0u16; 1024];
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        // Keeps the dialog in front of us, also in fullscreen.
        hwndOwner: WINDOW.load(Ordering::Relaxed),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: all buffers outlive the call and their sizes are right.
    if unsafe { GetOpenFileNameW(&raw mut o) } == 0 {
        return None;
    }
    let len = file.iter().position(|c| *c == 0)?;
    Some(std::ffi::OsString::from_wide(&file[..len]).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_entry_gets_the_new_version() {
        use windows_sys::Win32::System::Registry::{REG_SZ, RegDeleteTreeW, RegSetKeyValueW};
        let key = format!(r"Software\GStream-test-{}", std::process::id());
        let home = std::env::temp_dir();
        // With a backslash at the end, like the installer writes it.
        let place = wide(&format!("{}\\", home.display()));
        // SAFETY: NUL-terminated names, and the value is as long as stated.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(&key).as_ptr(),
                wide("InstallLocation").as_ptr(),
                REG_SZ,
                place.as_ptr().cast(),
                size_of_val(&place[..]) as u32,
            )
        };
        assert_eq!(rc, 0);
        let shown = || registry_string(HKEY_CURRENT_USER, &key, "DisplayVersion");
        rename_installed(&key, std::path::Path::new(r"C:\Windows"), "9.9.9");
        let other = shown();
        rename_installed(&key, &home, "9.9.9");
        let own = shown();
        // SAFETY: a NUL-terminated name.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
        assert_eq!((other, own.as_deref()), (None, Some("9.9.9")));
    }
}
