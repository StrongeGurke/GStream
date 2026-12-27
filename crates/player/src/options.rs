//! User-facing playback options and how they translate to mpv.

/// Which decoder to try first. mpv falls back to software when the GPU lacks a codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HwDecoder {
    Auto,
    D3d11va,
    Nvdec,
    Vulkan,
    /// Decodes on the GPU but hands frames over through memory. Slower, but gets along with
    /// more drivers.
    Copy,
    Software,
}

impl HwDecoder {
    pub fn mpv(self) -> &'static str {
        match self {
            // D3D11VA is zero-copy with our D3D11 renderer on NVIDIA, AMD and Intel alike.
            Self::Auto => "d3d11va,nvdec,auto-safe",
            Self::D3d11va => "d3d11va,d3d11va-copy",
            Self::Nvdec => "nvdec,nvdec-copy",
            Self::Vulkan => "vulkan,vulkan-copy",
            Self::Copy => "d3d11va-copy,nvdec-copy,auto-copy-safe",
            Self::Software => "no",
        }
    }
}

/// Cost/quality trade-off of scaling, debanding and tone mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Quality {
    Fast,
    Balanced,
    High,
}

impl Quality {
    fn props(self) -> [(&'static str, &'static str); 7] {
        let (scale, dscale, cscale, deband, dither, sigmoid, peak) = match self {
            Self::Fast => ("bilinear", "bilinear", "bilinear", "no", "no", "no", "no"),
            Self::Balanced => (
                "spline36", "mitchell", "spline36", "no", "auto", "yes", "auto",
            ),
            Self::High => (
                "ewa_lanczossharp",
                "hermite",
                "ewa_lanczossharp",
                "yes",
                "auto",
                "yes",
                "yes",
            ),
        };
        [
            ("scale", scale),
            ("dscale", dscale),
            ("cscale", cscale),
            ("deband", deband),
            ("dither-depth", dither),
            ("sigmoid-upscaling", sigmoid),
            ("hdr-compute-peak", peak),
        ]
    }
}

/// Driver-side AI upscaling through the D3D11 video processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Upscaler {
    Off,
    Nvidia,
    Intel,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlayerOptions {
    pub decoder: HwDecoder,
    pub quality: Quality,
    pub upscaler: Upscaler,
    /// Adapter description, empty for the system default.
    pub adapter: String,
    /// Pass HDR metadata to the display instead of tone mapping to SDR.
    pub hdr: bool,
    pub smooth_motion: bool,
    pub passthrough: bool,
    /// Output as the engine names it, `auto` follows Windows.
    pub audio_device: String,
    /// Keeps other apps silent and avoids the Windows mixer.
    pub exclusive: bool,
    /// Down-mix everything to stereo.
    pub stereo: bool,
    pub normalize: bool,
    /// Tone controls in dB.
    pub bass: i8,
    pub treble: i8,
    pub cache_mb: u32,
    pub sub_scale: f32,
    /// 0 = top, 100 = bottom.
    pub sub_pos: u32,
    pub sub_color: String,
    pub sub_background: bool,
    /// Family name, empty for the default.
    pub sub_font: String,
    pub sub_bold: bool,
    pub sub_outline: f32,
    /// Apply our style to ASS subtitles as well.
    pub sub_override: bool,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self {
            decoder: HwDecoder::Auto,
            quality: Quality::Balanced,
            upscaler: Upscaler::Off,
            adapter: String::new(),
            hdr: true,
            smooth_motion: false,
            passthrough: false,
            audio_device: "auto".into(),
            exclusive: false,
            stereo: false,
            normalize: false,
            bass: 0,
            treble: 0,
            cache_mb: 256,
            sub_scale: 1.0,
            sub_pos: 100,
            sub_color: "#FFFFFF".into(),
            sub_background: false,
            sub_font: String::new(),
            sub_bold: false,
            sub_outline: 1.65,
            sub_override: false,
        }
    }
}

impl PlayerOptions {
    /// Sound that goes to a receiver untouched can't be filtered.
    fn filters(&self) -> String {
        if self.passthrough {
            return String::new();
        }
        let mut out = Vec::new();
        if self.bass != 0 {
            out.push(format!("lavfi=[bass=g={}:f=110]", self.bass));
        }
        if self.treble != 0 {
            out.push(format!("lavfi=[treble=g={}:f=4000]", self.treble));
        }
        if self.normalize {
            out.push("lavfi=[dynaudnorm=f=250:g=15:m=6]".into());
        } else if self.bass > 0 || self.treble > 0 {
            // Louder frequencies must not clip.
            out.push("lavfi=[alimiter=limit=0.97:level=false]".into());
        }
        out.join(",")
    }

    /// Properties that can be changed at any time, also during playback.
    pub fn properties(&self) -> Vec<(&'static str, String)> {
        let yes_no = |b: bool| if b { "yes" } else { "no" }.to_owned();
        let mut out: Vec<(&'static str, String)> = self
            .quality
            .props()
            .into_iter()
            .map(|(k, v)| (k, v.to_owned()))
            .collect();
        out.extend([
            ("hwdec", self.decoder.mpv().to_owned()),
            ("target-colorspace-hint", yes_no(self.hdr)),
            (
                "video-sync",
                if self.smooth_motion {
                    "display-resample"
                } else {
                    "audio"
                }
                .to_owned(),
            ),
            ("interpolation", yes_no(self.smooth_motion)),
            (
                "audio-spdif",
                if self.passthrough {
                    "ac3,eac3,dts-hd,truehd"
                } else {
                    ""
                }
                .to_owned(),
            ),
            ("audio-device", self.audio_device.clone()),
            ("audio-exclusive", yes_no(self.exclusive)),
            (
                "audio-channels",
                if self.stereo { "stereo" } else { "auto-safe" }.to_owned(),
            ),
            ("af", self.filters()),
            ("demuxer-max-bytes", format!("{}MiB", self.cache_mb)),
            (
                "demuxer-max-back-bytes",
                format!("{}MiB", self.cache_mb / 4),
            ),
            ("sub-scale", format!("{:.2}", self.sub_scale)),
            ("sub-pos", self.sub_pos.to_string()),
            ("sub-color", self.sub_color.clone()),
            (
                "sub-font",
                if self.sub_font.is_empty() {
                    "sans-serif".into()
                } else {
                    self.sub_font.clone()
                },
            ),
            ("sub-bold", yes_no(self.sub_bold)),
            ("sub-outline-size", format!("{:.2}", self.sub_outline)),
            (
                "sub-border-style",
                if self.sub_background {
                    "background-box"
                } else {
                    "outline-and-shadow"
                }
                .to_owned(),
            ),
            (
                "sub-ass-override",
                if self.sub_override { "force" } else { "scale" }.to_owned(),
            ),
            (
                "vf",
                match self.upscaler {
                    Upscaler::Off => String::new(),
                    Upscaler::Nvidia => "d3d11vpp=scale=2:scaling-mode=nvidia".into(),
                    Upscaler::Intel => "d3d11vpp=scale=2:scaling-mode=intel".into(),
                },
            ),
        ]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(o: &PlayerOptions, key: &str) -> String {
        o.properties()
            .into_iter()
            .find(|(k, _)| *k == key)
            .unwrap()
            .1
    }

    #[test]
    fn defaults_prefer_zero_copy_gpu_decoding() {
        let o = PlayerOptions::default();
        assert!(get(&o, "hwdec").starts_with("d3d11va"));
        assert_eq!(get(&o, "vf"), "");
    }

    #[test]
    fn passthrough_disables_filters() {
        let o = PlayerOptions {
            passthrough: true,
            normalize: true,
            ..Default::default()
        };
        assert_eq!(get(&o, "af"), "");
        assert!(get(&o, "audio-spdif").contains("truehd"));
    }
}
