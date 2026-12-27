# 0001: egui above a native mpv surface

Status: accepted, 2026-12-26

## Context

GStream needs hardware decoding on every GPU vendor, HDR, all common formats and subtitles, and a custom,
animated UI on top of the video. It must not be a web wrapper.

## Decision

- **Playback: libmpv** (`vo=gpu-next`, D3D11, `hwdec=d3d11va` first). Decoded frames stay on the GPU.
  It covers practically every container, codec and subtitle format, so the server rarely has to transcode.
- **UI: egui/eframe on wgpu (DX12)**. Pure Rust, immediate mode, small, and every pixel is ours to draw.
- **Composition:** mpv renders into its own native child window. The egui surface is a transparent
  DirectComposition layer above it (`present_above_child_windows`). Where video should be visible the UI
  paints `Shape::Clear`. Video frames are never copied through the UI.
- libmpv is loaded at run time and is the LGPL build, so GStream itself can stay MIT.

## Alternatives

| Option | Why not |
| --- | --- |
| mpv render API into a UI texture | OpenGL or software only, costs a copy per frame and loses HDR output |
| GStreamer or Media Foundation | weaker format and ASS subtitle coverage, more per-vendor work |
| Tauri, Electron | web wrapper |
| Slint, Iced | no simple way to put a transparent UI above a native video window |

## Consequences

- Windows only for now. The API crate is portable, the video host window and credential store are not.
- mpv calls can block while a stream opens, so they never run on the UI thread (`crates/player/src/player.rs`).
- egui redraws the whole window, so nothing may request continuous repaints while idle.
