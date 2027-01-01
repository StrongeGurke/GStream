//! Finds out what this PC can really do and derives matching settings. Only runs on request.

use crate::i18n::{mark, tr, tr_with};
use gstream_player::{HwDecoder, Quality, Upscaler};
#[cfg(windows)]
use windows::Win32::Foundation::HMODULE;
#[cfg(windows)]
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
#[cfg(windows)]
use windows::Win32::Graphics::Direct3D11::*;
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010,
};
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIDevice,
    IDXGIFactory1, IDXGIOutput6,
};
#[cfg(windows)]
use windows::core::{GUID, Interface};

use crate::config::Config;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    pub cpu: String,
    pub threads: usize,
    pub memory_gb: f32,
    pub on_battery: bool,
    pub gpus: Vec<Adapter>,
    pub screens: Vec<Screen>,
    /// A phone or tablet, which runs on its battery most of the time and shares one chip.
    pub mobile: bool,
    /// Why the system itself asks to hold back right now.
    pub held_back: Option<HeldBack>,
}

/// What Android says about its own state, asked at each detection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Only Android says it.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum HeldBack {
    BatterySaver,
    Warm,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub vendor: u32,
    pub driver: String,
    pub video_memory_gb: f32,
    /// At least one screen is connected to it.
    pub has_screen: bool,
    /// Formats for which the driver really created a decoder.
    pub codecs: Vec<Codec>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Codec {
    pub name: &'static str,
    pub uhd: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub hdr: bool,
    pub bits: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Efficient,
    Balanced,
    Quality,
}

impl Profile {
    pub const ALL: [Self; 3] = [Self::Efficient, Self::Balanced, Self::Quality];

    pub fn name(self) -> &'static str {
        match self {
            Self::Efficient => tr("Power Efficient"),
            Self::Balanced => tr("Balanced"),
            Self::Quality => tr("Quality"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Efficient => tr("Least power and memory. For laptops and older PCs."),
            Self::Balanced => tr("Sharp scaling and correct HDR at little cost."),
            Self::Quality => tr("Best scaling, debanding and HDR analysis. For strong GPUs."),
        }
    }

    fn values(self) -> (Quality, u32) {
        match self {
            Self::Efficient => (Quality::Fast, 128),
            Self::Balanced => (Quality::Balanced, 256),
            Self::Quality => (Quality::High, 512),
        }
    }

    pub fn apply(self, cfg: &mut Config) {
        let (quality, cache) = self.values();
        cfg.quality = Some(quality);
        cfg.player.quality = quality;
        cfg.player.cache_mb = cache;
        // Worth their cost only for people who chose them on purpose.
        cfg.player.upscaler = Upscaler::Off;
        cfg.player.smooth_motion = false;
    }

    /// The profile the settings match, if nobody changed single values.
    pub fn current(cfg: &Config) -> Option<Self> {
        Self::ALL.into_iter().find(|p| {
            let (quality, cache) = p.values();
            cfg.quality == Some(quality)
                && cfg.player.cache_mb == cache
                && cfg.player.upscaler == Upscaler::Off
                && !cfg.player.smooth_motion
        })
    }
}

/// What detection suggests for this PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub profile: Profile,
    pub decoder: HwDecoder,
    /// Adapter for playback, empty for the system default.
    pub adapter: String,
    /// Why, in words for the user.
    pub reasons: Vec<String>,
}

impl Hardware {
    pub fn plan(&self) -> Plan {
        let mut reasons = Vec::new();
        // The GPU driving the screen shows frames without copying them between cards. Another
        // one is only worth that when it decodes more formats.
        let useful = |a: &Adapter| a.codecs.len();
        let shown = self
            .gpus
            .iter()
            .find(|a| a.has_screen)
            .or(self.gpus.first());
        let best = self.gpus.iter().max_by_key(|a| useful(a));
        let gpu = match (shown, best) {
            (Some(s), Some(b)) if useful(b) > useful(s) + 1 => {
                reasons.push(tr_with(
                    "{better} decodes more formats than {shown}.",
                    &[("better", &b.name), ("shown", &s.name)],
                ));
                Some(b)
            }
            (s, _) => s,
        };
        let decoder = match gpu {
            Some(g) if !g.codecs.is_empty() => {
                let how = if cfg!(target_os = "android") {
                    mark("Hardware decoding through MediaCodec for {list}.")
                } else {
                    mark("Hardware decoding through D3D11VA for {list}.")
                };
                reasons.push(tr_with(how, &[("list", &(list(&g.codecs)))]));
                HwDecoder::Auto
            }
            _ => {
                reasons.push(tr("No usable video decoder found, the CPU does the work.").into());
                HwDecoder::Software
            }
        };
        let memory = gpu.map_or(0.0, |g| g.video_memory_gb);
        // Phones report a bit less than they have and have no memory of the GPU's own.
        let enough = if self.mobile { 5.0 } else { 7.0 };
        let weak = self.threads <= 4 || self.memory_gb < enough || gpu.is_none();
        // On a phone the battery is no reason: it is how it is used. What the system says is.
        let saving = self.on_battery && !self.mobile;
        let held = self.held_back.map(|h| match h {
            HeldBack::BatterySaver => tr("Battery saver is on, so saving power comes first."),
            HeldBack::Warm => tr("The device is warm, so effects that cost performance stay off."),
        });
        let profile = if saving || weak || held.is_some() {
            reasons.push(match held {
                Some(why) => why.into(),
                None if saving => tr("Running on battery, so saving power comes first.").into(),
                None => tr("Limited resources, so effects that cost performance stay off.").into(),
            });
            Profile::Efficient
        } else if !self.mobile && memory >= 5.5 && self.threads >= 8 {
            reasons
                .push(tr("The graphics card has plenty of headroom for the best scaling.").into());
            Profile::Quality
        } else {
            reasons.push(tr("Good quality without working the graphics card hard.").into());
            Profile::Balanced
        };
        let adapter = match (gpu, shown) {
            (Some(g), Some(s)) if g != s => g.name.clone(),
            _ => String::new(),
        };
        Plan {
            profile,
            decoder,
            adapter,
            reasons,
        }
    }
}

impl Plan {
    pub fn apply(&self, cfg: &mut Config) {
        self.profile.apply(cfg);
        cfg.player.decoder = self.decoder;
        cfg.player.adapter.clone_from(&self.adapter);
    }
}

/// `H.264, HEVC and AV1`
pub fn list(codecs: &[Codec]) -> String {
    let names: Vec<&str> = codecs.iter().map(|c| c.name).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => tr_with(
            "{others} and {last}",
            &[("others", &(rest.join(", "))), ("last", &last)],
        ),
        Some((last, _)) => (*last).to_owned(),
        None => String::new(),
    }
}

/// Like `detect`, but looks again only after a while: screens come and go, cards rarely do. Also
/// not for the UI thread.
pub fn recent() -> Hardware {
    use std::time::{Duration, Instant};
    static LAST: std::sync::Mutex<Option<(Instant, Hardware)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match &*last {
        Some((at, hw)) if at.elapsed() < Duration::from_secs(600) => hw.clone(),
        _ => {
            let hw = detect();
            *last = Some((Instant::now(), hw.clone()));
            hw
        }
    }
}

#[cfg(windows)]
/// Takes a few hundred milliseconds, never call it on the UI thread.
pub fn detect() -> Hardware {
    let (cpu, threads, memory_gb, on_battery) = crate::system::machine();
    let mut hw = Hardware {
        cpu,
        threads,
        memory_gb,
        on_battery,
        ..Default::default()
    };
    // SAFETY: plain DXGI enumeration; all interfaces are reference counted by the crate.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return hw;
    };
    // SAFETY: as above, enumeration ends with an error.
    for adapter in (0..).map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok()) {
        if let Some((gpu, screens)) = inspect(&adapter) {
            // The same card can be listed twice, e.g. through a remote session.
            if !hw.gpus.iter().any(|g| g.name == gpu.name) {
                hw.gpus.push(gpu);
            }
            hw.screens.extend(screens);
        }
    }
    hw
}

#[cfg(windows)]
fn inspect(adapter: &IDXGIAdapter1) -> Option<(Adapter, Vec<Screen>)> {
    // SAFETY: valid interface, the description is returned by value.
    let desc = unsafe { adapter.GetDesc1() }.ok()?;
    if DXGI_ADAPTER_FLAG(desc.Flags as i32).0 & DXGI_ADAPTER_FLAG_SOFTWARE.0 != 0 {
        return None;
    }
    // SAFETY: valid interface; this is the documented way to get the driver version.
    let driver = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.map_or_else(
        |_| String::new(),
        |v| {
            let part = |shift: u32| (v >> shift) & 0xFFFF;
            format!("{}.{}.{}.{}", part(48), part(32), part(16), part(0))
        },
    );
    let mut screens = Vec::new();
    // SAFETY: enumeration ends with an error.
    for output in (0..).map_while(|i| unsafe { adapter.EnumOutputs(i) }.ok()) {
        // SAFETY: valid interface.
        if let Some(d) = output
            .cast::<IDXGIOutput6>()
            .ok()
            .and_then(|o| unsafe { o.GetDesc1() }.ok())
        {
            let mode = crate::system::screen_mode(&d.DeviceName);
            screens.push(Screen {
                width: mode.0,
                height: mode.1,
                hz: mode.2,
                hdr: d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
                bits: d.BitsPerColor,
            });
        }
    }
    let end = desc.Description.iter().position(|c| *c == 0);
    Some((
        Adapter {
            name: String::from_utf16_lossy(&desc.Description[..end.unwrap_or(128)]),
            vendor: desc.VendorId,
            driver,
            video_memory_gb: desc.DedicatedVideoMemory as f32 / (1u64 << 30) as f32,
            has_screen: !screens.is_empty(),
            codecs: codecs(adapter).unwrap_or_default(),
        },
        screens,
    ))
}

#[cfg(windows)]
/// Asks the driver for a decoder per format instead of trusting model names.
fn codecs(adapter: &IDXGIAdapter1) -> windows::core::Result<Vec<Codec>> {
    let mut device: Option<ID3D11Device> = None;
    // SAFETY: the out pointer lives through the call; an explicit adapter needs driver type
    // UNKNOWN and no module.
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            None,
        )?;
    }
    let Some(device) = device else {
        return Ok(Vec::new());
    };
    let video: ID3D11VideoDevice = device.cast()?;
    let works = |profile: &GUID, format: DXGI_FORMAT, (w, h): (u32, u32)| {
        let desc = D3D11_VIDEO_DECODER_DESC {
            Guid: *profile,
            SampleWidth: w,
            SampleHeight: h,
            OutputFormat: format,
        };
        // SAFETY: valid interface and descriptions, the results are owned by the crate's types.
        unsafe {
            if !video
                .CheckVideoDecoderFormat(profile, format)
                .is_ok_and(|b| b.as_bool())
                || video.GetVideoDecoderConfigCount(&desc).unwrap_or(0) == 0
            {
                return false;
            }
            let mut config = D3D11_VIDEO_DECODER_CONFIG::default();
            video.GetVideoDecoderConfig(&desc, 0, &mut config).is_ok()
                && video.CreateVideoDecoder(&desc, &config).is_ok()
        }
    };
    let (n, p) = (DXGI_FORMAT_NV12, DXGI_FORMAT_P010);
    Ok([
        ("H.264", D3D11_DECODER_PROFILE_H264_VLD_NOFGT, n),
        ("HEVC", D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, n),
        ("HEVC 10-bit", D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10, p),
        ("VP9", D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0, n),
        (
            "VP9 10-bit",
            D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
            p,
        ),
        ("AV1", D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, n),
        ("AV1 10-bit", D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, p),
        ("MPEG-2", D3D11_DECODER_PROFILE_MPEG2_VLD, n),
    ]
    .iter()
    .filter(|(_, profile, format)| works(profile, *format, (1920, 1088)))
    .map(|(name, profile, format)| Codec {
        name,
        uhd: works(profile, *format, (3840, 2160)),
    })
    .collect())
}

/// Android has one GPU, and `MediaCodecList` says what it decodes.
#[cfg(not(windows))]
pub fn detect() -> Hardware {
    let (cpu, threads, memory_gb, on_battery) = crate::system::machine();
    let codecs: Vec<Codec> = crate::droid::codecs()
        .into_iter()
        .map(|(name, uhd)| Codec { name, uhd })
        .collect();
    Hardware {
        cpu,
        threads,
        memory_gb,
        on_battery,
        gpus: vec![Adapter {
            name: crate::droid::device().model,
            has_screen: true,
            codecs,
            ..Default::default()
        }],
        mobile: true,
        held_back: match crate::droid::held_back().as_str() {
            "saver" => Some(HeldBack::BatterySaver),
            "warm" => Some(HeldBack::Warm),
            _ => None,
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(name: &str, memory: f32, codecs: usize, has_screen: bool) -> Adapter {
        let all = ["H.264", "HEVC", "HEVC 10-bit", "VP9", "AV1"];
        Adapter {
            name: name.into(),
            video_memory_gb: memory,
            has_screen,
            codecs: all[..codecs]
                .iter()
                .map(|name| Codec { name, uhd: true })
                .collect(),
            ..Default::default()
        }
    }

    fn pc(gpus: Vec<Adapter>) -> Hardware {
        Hardware {
            threads: 16,
            memory_gb: 32.0,
            gpus,
            ..Default::default()
        }
    }

    #[test]
    fn strong_and_weak_machines_get_different_profiles() {
        let mut hw = pc(vec![gpu("Big", 12.0, 5, true)]);
        assert_eq!(hw.plan().profile, Profile::Quality);
        hw.on_battery = true;
        assert_eq!(hw.plan().profile, Profile::Efficient);
        assert_eq!(
            pc(vec![gpu("Integrated", 0.1, 5, true)]).plan().profile,
            Profile::Balanced
        );
    }

    #[test]
    fn a_phone_is_judged_by_what_it_can_and_what_the_system_asks() {
        let mut hw = Hardware {
            threads: 8,
            memory_gb: 7.3,
            gpus: vec![gpu("Phone", 0.0, 5, true)],
            mobile: true,
            // How phones are used: no reason to save.
            on_battery: true,
            ..Default::default()
        };
        assert_eq!(hw.plan().profile, Profile::Balanced);
        for held in [HeldBack::BatterySaver, HeldBack::Warm] {
            hw.held_back = Some(held);
            assert_eq!(hw.plan().profile, Profile::Efficient);
        }
        hw.held_back = None;
        hw.memory_gb = 3.6;
        assert_eq!(hw.plan().profile, Profile::Efficient);
    }

    #[test]
    fn adapter_follows_the_screen_unless_another_decodes_more() {
        let same = pc(vec![gpu("A", 8.0, 5, true), gpu("B", 0.5, 4, false)]).plan();
        assert_eq!(same.adapter, "");
        let better = pc(vec![gpu("Old", 1.0, 1, true), gpu("New", 8.0, 5, false)]).plan();
        assert_eq!(better.adapter, "New");
    }

    /// What typical AMD and Intel machines report.
    #[test]
    fn amd_and_intel_use_the_vendor_neutral_decoder() {
        let mut intel = gpu("Intel(R) Iris(R) Xe Graphics", 0.1, 5, true);
        intel.vendor = 0x8086;
        let mut amd = gpu("AMD Radeon RX 7800 XT", 16.0, 5, true);
        amd.vendor = 0x1002;
        for (card, profile) in [
            (intel.clone(), Profile::Balanced),
            (amd.clone(), Profile::Quality),
        ] {
            let plan = pc(vec![card]).plan();
            assert_eq!((plan.decoder, plan.profile), (HwDecoder::Auto, profile));
        }
        if cfg!(windows) {
            assert!(HwDecoder::Auto.mpv().starts_with("d3d11va,"));
        }
        // A laptop's screen usually hangs on the integrated chip: stay there, no copying.
        amd.has_screen = false;
        assert_eq!(pc(vec![intel, amd]).plan().adapter, "");
    }

    #[test]
    fn without_decoder_the_cpu_takes_over() {
        assert_eq!(pc(vec![]).plan().decoder, HwDecoder::Software);
        assert_eq!(
            pc(vec![gpu("Basic", 1.0, 0, true)]).plan().decoder,
            HwDecoder::Software
        );
    }

    #[test]
    fn applied_profiles_are_recognized() {
        let mut cfg = Config::default();
        assert_eq!(Profile::current(&cfg), None);
        for p in Profile::ALL {
            p.apply(&mut cfg);
            assert_eq!(Profile::current(&cfg), Some(p));
        }
        cfg.player.smooth_motion = true;
        assert_eq!(Profile::current(&cfg), None);
    }

    #[cfg(windows)]
    #[test]
    fn detection_never_fails() {
        // Build machines may have no GPU at all.
        let hw = detect();
        assert!(hw.threads > 0 && hw.memory_gb > 0.0);
        println!("{hw:#?}");
        hw.plan();
    }
}
