# Third-party components

GStream itself is released under the [MIT License](LICENSE). It ships with:

| Component | License | Source |
| --- | --- | --- |
| **libmpv** (`libmpv-2.dll`), including FFmpeg and other statically linked libraries | LGPL 2.1 or later; some included libraries use LGPL 3 or permissive licenses | [mpv at commit b7b815eabe](https://github.com/mpv-player/mpv/tree/b7b815eabe3beb235afb02a209cd080a5053eca3), built by [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild) (LGPL variant, `-Dgpl=false`) with the recipes from [shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake) |
| **Inter** typeface (reduced to the glyphs GStream uses) | SIL Open Font License 1.1 | [rsms/inter](https://github.com/rsms/inter) |
| **Phosphor Icons** | MIT | [phosphor-icons](https://github.com/phosphor-icons/core), through `egui-phosphor` |
| **Arti** | MIT or Apache 2.0 | [The Tor Project](https://gitlab.torproject.org/tpo/core/arti), Tor client in Rust |
| **AWS-LC** | ISC, Apache 2.0, MIT and BSD 3-Clause | [aws/aws-lc](https://github.com/aws/aws-lc), cryptography for TLS, through `aws-lc-rs` |
| **SQLite** | public domain | [sqlite.org](https://sqlite.org), used by Arti, through `rusqlite` |
| **Pixel Cats**, the pets | Free for use in projects, commercial ones too; the pictures may not be passed on as files | [Last tick](https://last-tick.itch.io/animated-pixel-cats-64x64). Only inside of `GStream.exe`, not in this repository and not under its MIT License |
| **Poring**, a pet | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | “[Poring](https://gbzoid.itch.io/poring)” © 2021 by Gbzoid, frames arranged on one sheet. Fan art of a character from Ragnarok Online |
| **Rust libraries** | mostly MIT and Apache 2.0 | full list with license texts in `licenses/rust-crates.txt` of every release |

libmpv is loaded at run time from the separate file `libmpv-2.dll` next to `GStream.exe`. You can replace
it with your own compatible build, as the LGPL intends. The exact archive used for a release, with its
checksum, is pinned in [`scripts/fetch-mpv.ps1`](scripts/fetch-mpv.ps1). The license texts are in the
`licenses` folder.

## Android

The APK holds libmpv and what it needs, built from source by
[`scripts/build-mpv-android.sh`](scripts/build-mpv-android.sh), which pins every version by commit:
[mpv](https://github.com/mpv-player/mpv) 0.42.0 (`-Dgpl=false`), [FFmpeg](https://github.com/FFmpeg/FFmpeg)
8.1.4 (LGPL 3, `--enable-version3` without `--enable-gpl`), [Mbed TLS](https://github.com/Mbed-TLS/mbedtls)
3.6.8 (Apache 2.0), [dav1d](https://github.com/videolan/dav1d) (BSD 2-Clause),
[FreeType](https://github.com/freetype/freetype) (FreeType License), [FriBidi](https://github.com/fribidi/fribidi)
(LGPL), [HarfBuzz](https://github.com/harfbuzz/harfbuzz) (MIT), [libass](https://github.com/libass/libass) (ISC)
and [libplacebo](https://github.com/haasn/libplacebo) (LGPL). The libraries are separate `.so` files that can be
replaced by rebuilding the APK; their licence texts are in the APK under `assets/native-licenses/`, and those
of the Rust libraries and of Inter under `assets/licenses/`.

Android builds contain **neither pet**: no Poring, as it is fan art of a character that belongs to Gravity, and
no cats, as their pictures may only be passed on inside of `GStream.exe`. The two rows for them above are about
Windows. Lists of popular titles from Stremio's Cinemeta are off on Android until switched on.

GStream is an independent project. It is not affiliated with or endorsed by the Jellyfin project, the Tor Project, Discord or Gravity.
