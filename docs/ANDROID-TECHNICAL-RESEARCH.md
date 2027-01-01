# Android port: technical research

Status of this document: written before the implementation, on 2026-12-31. It records what was looked at,
what was measured and what was decided.

## Starting point

- `main` = `8373a18`, release v3.6.0. CI, Audit and the Release workflow succeeded for this commit. It is the
  last verified Windows state and the base of `feature/android-port-v2`.
- Two earlier Android branches exist and were left untouched:

| Branch | Commits | What it is | Verified state |
| --- | --- | --- | --- |
| `claude/fervent-edison-7i3izl` | 1 (`9e864cf`) | every crate compiles for Android, JNI bridge | compile only |
| `claude/happy-curie-a3nbba` | 4 (up to `52fd941`) | library + `NativeActivity` subclass of 616 lines, `SurfaceView` for video, libmpv build script, docs | APK builds; in the emulator the window never showed a frame and the process aborted (SIGABRT). The session ended while debugging. |

Neither is merged. Single ideas are taken over only after reading and testing them again (see "Reused").

## What was looked at

| Source | Version | Finding |
| --- | --- | --- |
| [egui `examples/hello_android`](https://github.com/emilk/egui/tree/0.38.1/examples/hello_android) | tag `0.38.1` = `4c9460b`; identical on `74e4dac` (master, 2026-12-17) | The official template: `android_main`, `NativeOptions { android_app }`, **glow**, `android-native-activity`, no Java. Packaged with a patched fork of `cargo-apk`. |
| [eframe `Cargo.toml`](https://github.com/emilk/egui/blob/0.38.1/crates/eframe/Cargo.toml) | 0.38.1, GStream's lock file, latest release | Has `android-native-activity` and `android-game-activity`, both pass through to winit. `glow` and `wgpu` are independent. `accesskit` only with `game-activity`. |
| eframe sources `native/{wgpu,glow}_integration.rs` | 0.38.1 | Both renderers drop the surface on `Suspended` and create it again on `Resumed`. |
| winit `platform_impl/android` | 0.30.13 (latest stable; 0.31 is beta) | Handles touch and key events only. `TextEvent` is discarded. No insets, no IME text. |
| egui-winit `safe_area.rs` | 0.38.1 | Safe area only on iOS. |
| [`android-activity`](https://github.com/rust-mobile/android-activity) | 0.6.2 | `NativeActivity`: no Java needed, limited text input. `GameActivity`: AndroidX `games-activity` from Google Maven. |
| [`eframe_template`](https://github.com/emilk/eframe_template) | master | Desktop and web only. Not an Android template. |
| [`xbuild`](https://github.com/rust-mobile/xbuild) | master | Its own description says "unmaintained". |
| [`cargo-apk`](https://github.com/rust-mobile/cargo-apk) | master | Builds APKs without Gradle. The egui example needs a fork of it for a bug. |
| [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk) | 4.1.2 | Builds the `.so` files; Gradle packages them. |
| mpv `hwdec_aimagereader.c`, `render_gl.h` | v0.42.0 (`b0841e8`) | MediaCodec frames reach any GL/EGL context without copies, including the one of the render API. |
| [F-Droid quick start](https://f-droid.org/en/docs/Submitting_to_F-Droid_Quick_Start_Guide/), [inclusion policy](https://f-droid.org/docs/Inclusion_Policy/), [reproducible builds](https://f-droid.org/docs/Reproducible_Builds/) | read 2026-12-31 | See `F-DROID.md`. Reproducible builds are recommended, not required. |

## Prototype (outside of the repository)

`hello_android`'s entry point with a button, a text field and log output, eframe `=0.38.1`, GStream's lock
file, built with `cargo ndk` + Gradle 8.14.9 / AGP 8.13.2 / NDK 28.2. Run on the emulator, API 35, x86_64,
**without KVM** (software emulation).

| Check | glow | wgpu (default backends) |
| --- | --- | --- |
| Builds for arm64-v8a and x86_64 | yes | yes |
| APK size (two ABIs, debug) | 14.7 MB | 29.1 MB |
| Draws the interface | yes | not reached: **the emulator process itself died** (SwiftShader Vulkan, `SPIR-V ERROR: Invalid source language operand`) |
| Touch | yes | – |
| Soft keyboard opens | yes | – |
| Letters typed on the soft keyboard arrive | ASCII yes | – |
| Accented letter (long press) arrives | **no**, silently lost | – |
| Home, back to the app: state kept, redraws | yes | – |
| Rotation | yes (393×851 ↔ 851×393) | – |
| `AndroidApp::content_rect()` leaves out the system bars | **no**, it is the whole screen | – |

The wgpu result says something about this emulator, not about phones. It is still the only measurement there
is, and it goes against wgpu.

## Approaches compared

| Criterion | glow + `NativeActivity` (chosen) | wgpu + `NativeActivity` | `GameActivity` | second app in Kotlin |
| --- | --- | --- | --- | --- |
| Fits GStream | same UI code; only the start differs | same | same | two apps to keep alike |
| Upstream support | the official example | supported, no example | winit 0.30 drops its text events: no soft keyboard text | – |
| Video | mpv render API draws into the same GL frame | needs GL/Vulkan interop or a separate surface | – | ExoPlayer, AndroidX |
| Libraries from Google | none | none | AndroidX | AndroidX |
| Measured | works | crashed the test emulator | not tested, ruled out by the source code | – |

| Build tool | Verdict |
| --- | --- |
| **`cargo-ndk` + Gradle (chosen)** | what `android-activity` recommends for real apps, and what F-Droid's recipes expect |
| `cargo-apk` | no Gradle, so no Java, resources or signing setup of the usual kind; the example needs a fork |
| `xbuild` | unmaintained |

## Decision

1. **Entry point as in `hello_android`**: `android_main` → `eframe::run_native` with `android_app`.
2. **glow on Android, wgpu (DirectX 12) on Windows as before.** The interface code is the same; egui's
   painter is the only thing that differs.
3. **`android-native-activity`**, with a small Java subclass `MainActivity`. It does not replace eframe's
   activity handling. It holds only what was measured or read to be impossible from Rust:
   - an `InputConnection`, so that all characters of the soft keyboard arrive,
   - the system bar and keyboard insets,
   - calls that must run on Android's UI thread (hiding the system bars, keeping the screen on),
   - the Keystore for access tokens.
4. **Video through libmpv's OpenGL render API**, drawn into egui's framebuffer below the interface. No
   `SurfaceView`, no translucent window, no second surface to keep in step with rotation and backgrounding.
   Decoding with `hwdec=mediacodec` (zero copy through AImageReader), `mediacodec-copy` and software as
   fall-backs.
5. **libmpv built from pinned sources** as an LGPL build. No prebuilt package.
6. **rustls** for the app's own connections on Android, with the authorities of `AndroidCAStore`. Windows
   keeps Schannel.
7. **Build: `cargo ndk` + Gradle.** One way, used by the scripts, CI and the F-Droid recipe.

## Ruled out

- `GameActivity`: would not bring keyboard text with winit 0.30, and adds AndroidX.
- A `SurfaceView` below a translucent window (the earlier attempt): more moving parts, needs the UI thread,
  and in that attempt nothing was ever drawn. It stays the fall-back if the render API turns out too slow or
  HDR output becomes a goal.
- `rustls-platform-verifier`: needs a Java component of its own; reading `AndroidCAStore` is a few lines.

## Reused from `happy-curie`, after review

The pinned source list and configure flags of its libmpv build, the idea of handing the system's
certificates to rustls, the idea of stand-ins for Windows-only modules, and parts of its narrow-screen
layout. Each is checked again where it is taken over.

## Measured later in the real app

Two things only showed in the emulator, after both builds had succeeded:

- libmpv needs `libavdevice`, which wasn't packed; the player couldn't start. The build script now checks every
  needed library.
- While paused the picture was black: mpv copies its cached still frame from a floating point texture into the
  app's 8 bit one, which OpenGL ES refuses (`GL_INVALID_OPERATION`). Desktop GL allows it, so the Linux preview
  didn't show it. `fbo-format=rgb10_a2` on Android.

## Risks and open questions

| Risk | How it is met |
| --- | --- |
| Render API + MediaCodec untested on real hardware; emulator has no hardware decoder | software decoding is the fall-back; needs a phone |
| Every video frame also redraws the interface | with the controls hidden that is almost nothing; measure on a phone |
| HDR output | not possible through an SDR framebuffer; tone mapping by mpv |
| No screen reader support (accesskit needs `GameActivity`) | documented limit |
| winit 0.30 has no IME composition | the Java `InputConnection` delivers committed text only |
| Background playback, notification, headset buttons | need a foreground service and `MediaSession`; later |
| Emulator here has no KVM | real app tests run in GitHub Actions with KVM |

## Found while finishing the port (2027-01-01)

| Finding | Evidence | What was done |
| --- | --- | --- |
| GitHub runners set `ANDROID_NDK_HOME` to NDK 27.3, which the build scripts preferred: CI built everything with it while the documents said 28.2 | FFmpeg's configure line inside `libavutil.so` of the test APK named `ndk/27.3.13750724` | `scripts/android-ndk.sh` accepts 28.2.13676358 only |
| FFmpeg keeps its configure line, and with it the build folder, in the library; C file names too | `strings` on the libraries | prefix maps for all C code, the line scrubbed in `config.h` |
| mpv keeps meson's configuration line, its config folder and a leftover RUNPATH text | `strings libmpv.so` of the F-Droid build | left as it is: F-Droid always builds in the same folder, see `F-DROID.md` |
| The render API has no display rate and reads no colour space hint (mpv 0.42.0, `video/out/vo_libmpv.c`) | source | "Smooth motion" and "HDR output" are hidden on Android |
| The status bar looks cut off in portrait screenshots of the emulator | the same on the launcher before the app ran; SystemUI's window is 66 px high | nothing in the app; on the checklist for real devices |
| F-Droid removes `signingConfigs` from `build.gradle` before building | `fdroid build` log and diff | the remaining file is valid and builds unsigned |
