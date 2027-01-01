# 0018: GStream on Android

Status: accepted, 2026-12-31. Research and measurements: `../ANDROID-TECHNICAL-RESEARCH.md`.

## Context

The Windows app is egui above a native mpv window. Android should be the same app, from the same code, and fit
for F-Droid.

## Decision

- One code base. The app is a library with a thin Windows binary; Windows code is gated by target and keeps its
  behaviour, `portable/` holds stand-ins with the same names.
- Start as egui's `hello_android`: `android_main`, `NativeActivity`, **glow**. Windows keeps wgpu on DirectX 12.
- A small Java subclass of the activity for what Rust can't do: keyboard text, insets, UI-thread calls, Keystore,
  certificates, PDF pages, file picker. No AndroidX, no Google libraries.
- Video through libmpv's OpenGL render API into the interface's frame. No `SurfaceView`.
- libmpv built from pinned sources as LGPL, no prebuilt binaries.
- rustls on Android with the system's authorities.
- Build with `cargo ndk` and Gradle only.

## Consequences

- The interface is drawn again with every video frame; with the controls hidden that is little.
- HDR output isn't possible through this path.
- Screen readers need `GameActivity`, which winit 0.30 can't take text from.
- Two renderers: egui draws the same, but changes to custom painting should be looked at on both.

## Alternatives

| Option | Why not |
| --- | --- |
| A second app in Kotlin | two apps to keep alike |
| ExoPlayer | AndroidX media, weaker with ASS and picture subtitles |
| `SurfaceView` below a translucent window | more moving parts; the earlier attempt never drew a frame |
| wgpu on Android | the render API needs GL; the emulator crashed with it |
| `GameActivity` | winit 0.30 drops its text events |
| Prebuilt libmpv | binary of unknown origin, not allowed in F-Droid |

## Added while finishing the port

- No built-in pet on Android: Poring is fan art of another company's character, and the cats' licence keeps
  them inside of `GStream.exe`. A new picture wasn't drawn for it.
- Cinemeta, a service that isn't free, starts switched off on Android. Windows keeps it on.
- One pinned NDK for every build, and no folders of the build machine in FFmpeg or the Rust library.

