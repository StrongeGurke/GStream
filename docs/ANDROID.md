# GStream on Android

The same app as on Windows, from the same code and with the same interface. Why it is built this way:
`ANDROID-TECHNICAL-RESEARCH.md` and `decisions/0018-android.md`.

## Build

One way only: `cargo ndk` builds the Rust library, Gradle packs the APK.

You need Rust 1.96 or later with the targets `aarch64-linux-android` (and `x86_64-linux-android` for the
emulator), [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) 4, the Android SDK (`platforms;android-36`,
`build-tools;36.0.0`, `ndk;28.2.13676358`), JDK 17 or newer, Gradle 8.14, and for libmpv: git, meson,
ninja, nasm, pkg-config, make, CMake and Python with jinja2.

```sh
export ANDROID_HOME=$HOME/Android/Sdk
./scripts/build-mpv-android.sh arm64-v8a          # once, about 10 minutes; writes vendor/android/
./scripts/build-android.sh debug arm64-v8a        # android/app/build/outputs/apk/debug/
./scripts/build-android.sh release arm64-v8a      # unsigned
```

A release APK must be signed with a key that is kept outside of the repository
(`apksigner sign --ks …`). There is none yet, and nothing publishes an APK.

Minimum: Android 8.0 (API 26). Target: API 36. 16 KiB page sizes are supported.

## How it fits together

| | Windows | Android |
| --- | --- | --- |
| Start | `main.rs` → `lib.rs` | `android_main` in `android.rs`, `MainActivity.java` |
| Drawing | wgpu on DirectX 12 | glow on OpenGL ES, as egui's `hello_android` |
| Video | libmpv into a child window below the interface | libmpv's render API into the interface's frame (`video_layer.rs`, `player/video.rs`) |
| Decoder | D3D11VA, NVDEC, Vulkan | MediaCodec, software as fall-back |
| TLS | Schannel | rustls with the authorities of `AndroidCAStore`; mpv checks with the same list |
| Access tokens | Credential Manager | AES-GCM with a key in the Android Keystore |
| Text input | winit | an `InputConnection`, winit delivers no keyboard text beyond ASCII |
| Back | Esc, Backspace | the back gesture is Esc; on Home it leaves the app |
| Updates | by itself, signed | the store that installed it |
| Stand-ins | | `crates/app/src/portable/`, `player/host_gl.rs` |

`droid.rs` is what the shared code asks of Android. On Linux it answers with made-up values.

## Looking at it without a device

- **Linux preview** (same renderer and video path as Android): needs X11, and for video mpv 0.38 or newer
  (distributions often ship an older one, which can't load files).
  `GSTREAM_PROFILE=/tmp/p GSTREAM_DRIVE=/tmp/p.cmds GSTREAM_SIZE=393x852 cargo run -p gstream`
- **Emulator**: `.github/workflows/android.yml` builds the APK and runs `scripts/android-smoke.py` in an
  emulator with KVM against a real Jellyfin server: sign-in, search, direct play, pause, rotation, leaving
  and coming back. Screenshots and the log are artifacts of the run.
- Without KVM the emulator takes many minutes and shows "isn't responding" dialogs of the system itself.
  Its Vulkan (SwiftShader) crashed the emulator with wgpu, which is one reason glow is used.

## What works, what doesn't

"Emulator" means seen working on an Android 15 x86_64 emulator against Jellyfin 12.4. **Nothing has run on a
real device yet.**

| Feature | State |
| --- | --- |
| Setup, sign-in, token kept over restarts | emulator |
| Home, search, detail pages, island navigation, pet | emulator |
| Settings, themes (AMOLED, Nekora, Biscuit), languages | emulator |
| Soft keyboard, including accented letters | emulator |
| Status bar, navigation bar, cutout, keyboard insets, rotation | emulator |
| Direct play, pause, audio track, subtitles, mini player, full screen, back | emulator, software decoding |
| Playback report to the server (DirectPlay, position) | emulator |
| Surface recreation after leaving and coming back | emulator |
| **Hardware decoding (MediaCodec), HDR, 10-bit, AV1** | **not tried on hardware** |
| Audio output quality, passthrough, Bluetooth | not tried |
| Books (PDF through `PdfRenderer`, EPUB, CBZ/CBR), photo viewer, file picker | built, not tried |
| Tor mode, app lock, Seerr, Trakt, SyncPlay, remote control | same code as Windows, not tried on Android |
| Music in the background, lock screen controls, headset buttons | **missing** (needs `MediaSession` and a foreground service); playback pauses when the app leaves the screen |
| Android picture-in-picture | missing; the button shows the in-app small player |
| Notifications, controllers beyond arrow keys, screen reader | missing (accessibility in eframe needs `GameActivity`) |
| Paste from the system clipboard into a field | missing (the keyboard's clipboard works); copying works |
| Cats (pet pictures) | not in Android builds, their licence allows them only inside `GStream.exe` |
| Discord, taskbar, AI upscaling, exclusive audio, own updates | Windows only, hidden |

## Known limits

- While the app is in the background it draws nothing and reports nothing; playback is paused by `onStop`.
- On phones in landscape the camera cutout stays black beside the video.
- A self-signed server certificate works if it is installed as a CA on the device.

## To try on real hardware

1. Play H.264, HEVC 10-bit and AV1; playback info should name `mediacodec` and drop few frames. Compare
   battery and heat over an hour.
2. Pause, seek and pause again with MediaCodec (the picture must stay).
3. Full screen, turning, mini player, home button and back, screen off and on.
4. Audio tracks, text and picture subtitles, two subtitles, next episode.
5. Server behind HTTPS with a public and with a self-installed certificate.
6. Keyboard: password with special characters and umlauts, several keyboards.
7. Back gesture from every page, predictive back off.
8. Tablet, foldable, split screen.
