# F-Droid

Goal: the official F-Droid repository. **GStream is not ready to be submitted yet.** This says why.
Sources: [quick start](https://f-droid.org/en/docs/Submitting_to_F-Droid_Quick_Start_Guide/),
[inclusion policy](https://f-droid.org/docs/Inclusion_Policy/),
[reproducible builds](https://f-droid.org/docs/Reproducible_Builds/), read 2026-12-31.

## Required by the policy

| Requirement | State |
| --- | --- |
| FOSS licence, public source | MIT, public on GitHub |
| All dependencies free | 568 crates checked with `cargo metadata` for `aarch64-linux-android`: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, Unlicense, CC0, 0BSD, MPL-2.0 (`option-ext`), CDLA-Permissive-2.0 (`webpki-roots`, a data licence) |
| No Java libraries, Google services, tracking or ads | `releaseRuntimeClasspath` is empty; no such code |
| Free build tools | Rust, Android SDK and NDK, Gradle, Android Gradle plugin, meson, cargo-ndk |
| No prebuilt binaries in the APK | libmpv, FFmpeg and everything below is built from pinned commits (`scripts/build-mpv-android.sh`) |
| LGPL obligations | FFmpeg `--enable-version3` without `--enable-gpl` (mbedTLS is Apache 2.0, so LGPL 3); mpv `-Dgpl=false`; separate replaceable `.so` files; licence texts in `assets/native-licenses/` |
| No downloading of executables | the app has no updater on Android |
| Unique application id | `io.github.strongegurke.gstream` |
| Permissions | only `INTERNET` |

## Recommended, not required

- **Reproducible builds**: not verified. Prepared: `Cargo.lock`, pinned native sources, NDK, build tools, AGP,
  `codegen-units = 1`, build paths remapped. Not pinned: the Rust version (the recipe should name one) and the
  system's meson/nasm.
- Fastlane metadata: `fastlane/metadata/android/`. Changelog files per version code.

## Open before submitting

1. **Real devices**: playback, hardware decoding and audio have only run in an emulator.
2. **A tagged release that contains the Android app**; the recipe's commit points at it.
3. **The recipe** `fdroid/io.github.strongegurke.gstream.yml` has never run through `fdroid build`. Expect work
   on how the native sources are fetched (F-Droid prefers `srclibs`; the script uses what already lies in
   `$MPV_WORK/src/<name>`) and on installing Rust.
4. **Decisions for the maintainer** (below).

## Anti-features and reviewer questions

| Topic | State |
| --- | --- |
| `NonFreeNet` | rows of popular titles come from Stremio's Cinemeta, on by default. Declare it, or switch it off by default on Android. Not decided. |
| Poring pet | the art is CC BY 4.0 but shows a Ragnarok Online character (Gravity's trademark). A reviewer may object. Removing the pack is small; not decided. |
| Optional online services | Seerr, Trakt, Gelato are server software the user chooses; the assistant's online model and Tor are off by default. |
| Arti from a git revision | free source, but a reviewer may ask why not crates.io (see `Cargo.toml`). |
| Age of the project | F-Droid expects about six months of public development; the repository is younger. |

The licence of GStream stays as it is; nothing here needs it changed. Legal compatibility was checked from the
declared licences and build options, not by a lawyer.

## Updates

F-Droid manages updates. The app never installs an APK and never asks GitHub for a version on Android.
