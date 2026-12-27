//! What the bundled engine can play, in the names Jellyfin uses.

use std::sync::OnceLock;

use gstream_api::Capabilities;
use gstream_player::Support;

/// Formats worth telling the server about. Only those the engine reports are claimed.
const VIDEO: &str = "h264,hevc,av1,vp9,vp8,vvc,mpeg2video,mpeg1video,mpeg4,msmpeg4v3,msmpeg4v2,msmpeg4v1,\
    vc1,wmv3,wmv2,wmv1,theora,prores,mjpeg,dvvideo,dnxhd,ffv1,flv1,vp6f,vp6,h263,rv40,rv30,rv20,\
    rv10,svq3,svq1,cinepak,cavs,avs3,huffyuv,utvideo,rawvideo,v210,apv,cfhd";
const AUDIO: &str = "aac,aac_latm,mp3,mp2,mp1,ac3,eac3,dts,truehd,mlp,flac,alac,opus,vorbis,wmav2,wmav1,wmapro,\
    wmalossless,wmavoice,ape,wavpack,tta,tak,musepack7,musepack8,cook,ralf,sipr,atrac3,atrac3p,\
    amr_nb,amr_wb,gsm,gsm_ms,speex,ac4,dsd_lsbf,dsd_msbf,dsd_lsbf_planar,dsd_msbf_planar,\
    adpcm_ms,adpcm_ima_wav,adpcm_ima_qt,adpcm_swf,nellymoser,pcm_alaw,pcm_mulaw,pcm_bluray,\
    pcm_dvd,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f32be,\
    pcm_f64le,pcm_u8,pcm_s8";
/// Jellyfin's name and the demuxer it needs.
const CONTAINERS: [(&str, &str); 48] = [
    ("mkv", "matroska"),
    ("matroska", "matroska"),
    ("webm", "webm"),
    ("mka", "matroska"),
    ("mp4", "mp4"),
    ("m4v", "mp4"),
    ("mov", "mov"),
    ("m4a", "m4a"),
    ("m4b", "mp4"),
    ("3gp", "3gp"),
    ("3g2", "3g2"),
    ("mj2", "mj2"),
    ("ts", "mpegts"),
    ("mpegts", "mpegts"),
    ("m2ts", "mpegts"),
    ("mts", "mpegts"),
    ("mpeg", "mpeg"),
    ("mpg", "mpeg"),
    ("vob", "mpeg"),
    ("avi", "avi"),
    ("divx", "avi"),
    ("asf", "asf"),
    ("wmv", "asf"),
    ("wma", "asf"),
    ("flv", "flv"),
    ("f4v", "mp4"),
    ("ogg", "ogg"),
    ("ogv", "ogg"),
    ("oga", "ogg"),
    ("ogm", "ogg"),
    ("opus", "ogg"),
    ("rm", "rm"),
    ("rmvb", "rm"),
    ("dv", "dv"),
    ("mxf", "mxf"),
    ("nut", "nut"),
    ("wtv", "wtv"),
    ("mp3", "mp3"),
    ("flac", "flac"),
    ("wav", "wav"),
    ("aac", "aac"),
    ("ac3", "ac3"),
    ("dts", "dts"),
    ("ape", "ape"),
    ("aiff", "aiff"),
    ("wv", "wv"),
    ("dsf", "dsf"),
    ("caf", "caf"),
];

static FOUND: OnceLock<Support> = OnceLock::new();

/// Asks the engine once. The first call takes a moment, so never make it on the UI thread.
pub fn support() -> &'static Support {
    FOUND.get_or_init(|| Support::detect().unwrap_or_default())
}

/// What is known without asking the engine. Empty means "don't rule anything out".
pub fn known() -> Capabilities {
    FOUND.get().map(from).unwrap_or_default()
}

pub fn capabilities() -> Capabilities {
    from(support())
}

fn from(s: &Support) -> Capabilities {
    let known = |list: &str| -> Vec<String> {
        list.split(',')
            .filter(|c| s.codecs.iter().any(|x| x == c))
            .map(str::to_owned)
            .collect()
    };
    Capabilities {
        video: known(VIDEO),
        audio: known(AUDIO),
        containers: CONTAINERS
            .iter()
            .filter(|(_, demuxer)| s.containers.iter().any(|x| x == demuxer))
            .map(|(name, _)| (*name).to_owned())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_only_what_the_engine_reports() {
        let c = from(&Support {
            codecs: vec!["h264".into(), "aac".into(), "png".into()],
            containers: vec!["matroska".into()],
            ..Default::default()
        });
        assert_eq!(
            (c.video, c.audio),
            (vec!["h264".into()], vec!["aac".into()])
        );
        assert_eq!(c.containers, ["mkv", "matroska", "mka"]);
    }

    #[test]
    #[ignore = "needs libmpv-2.dll"]
    fn bundled_engine_covers_common_formats() {
        let c = capabilities();
        for v in ["h264", "hevc", "av1", "vp9", "vvc", "mpeg2video", "vc1"] {
            assert!(c.video(v), "{v}");
        }
        for a in ["aac", "ac3", "eac3", "dts", "dca", "truehd", "opus", "flac"] {
            assert!(c.audio(a), "{a}");
        }
        assert!(!c.audio("ac4"));
        assert!(c.containers.iter().any(|x| x == "ts"));
    }
}
