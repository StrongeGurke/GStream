# 0018: GStream on Android

Status: accepted, 2026-12-31

## Context

The Windows app is egui above a native mpv surface. Android should be the same app, from the same code, and
fit for F-Droid.

## Decision

- **One crate, one code base.** The app is a library with a thin Windows binary. Windows code is gated by
  target and unchanged; `portable/` holds stand-ins with the same names.
- **`NativeActivity` with a small Java subclass**, not GameActivity: no AndroidX and no Google libraries, and
  eframe supports it. The price is that there is no screen reader support yet.
- **Video in a `SurfaceView` below the window**, the counterpart of the child window on Windows. The window is
  translucent where video shows.
- **libmpv built from source** (LGPL), for direct play of what the server holds. Prebuilt libraries would not
  get into F-Droid.
- **rustls** for the app's own connections; the certificates come from Android's store, the user's included.
  mpv verifies them with the same list.

## Alternatives

| Option | Why not |
| --- | --- |
| A second app in Kotlin | two apps to keep alike, against the point of the port |
| ExoPlayer | AndroidX media, and weaker with ASS and picture subtitles |
| mpv's render API into an egui texture | a copy per frame, no direct decoder output |
| Prebuilt libmpv from Maven | a binary of unknown origin, not allowed in F-Droid |
