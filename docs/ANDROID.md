# GStream on Android

The same app as on Windows, from the same code. Why it is built this way: `decisions/0018-android.md`.

## Build

You need: Rust 1.96 or later with the targets `aarch64-linux-android` (and `x86_64-linux-android`
for the emulator), [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) 4, the Android SDK
(`platforms;android-36`, `build-tools;36.0.0`, `ndk;28.2.13676358`), JDK 17 or newer, Gradle 8.14,
and for libmpv: git, meson, ninja, nasm, pkg-config, make, CMake and Python with jinja2.

```sh
export ANDROID_HOME=$HOME/Android/Sdk
./scripts/build-mpv-android.sh arm64-v8a      # once, about 15 minutes; writes vendor/android/
./scripts/build-android.sh debug arm64-v8a    # android/app/build/outputs/apk/debug/
./scripts/build-android.sh release arm64-v8a  # unsigned
```

A release APK must be signed with a key that is kept outside of the repository
(`apksigner sign --ks …`). There is none yet, and no workflow publishes an APK.

`.github/workflows/android.yml` builds a debug APK for both ABIs as an artifact for testing.

Minimum: Android 8.0 (API 26). Target: API 36.

## How it fits together

| | Windows | Android |
| --- | --- | --- |
| Start | `main.rs` | `android.rs` (`android_main`), `GStreamActivity.java` |
| Drawing | wgpu on DirectX 12 | wgpu on Vulkan or OpenGL ES |
| Video | libmpv into a child window below the interface | libmpv into a `SurfaceView` below the window |
| Decoder | D3D11VA, NVDEC, Vulkan | MediaCodec |
| TLS | Schannel | rustls with the certificates of `AndroidCAStore`; mpv checks them too |
| Access tokens | Credential Manager | AES-GCM with a key in the Android Keystore |
| Updates | by itself, signed | the store that installed it |
| Stand-ins | | `crates/app/src/portable/` |

`droid.rs` is what the shared code asks of Android. On Linux it answers with made-up values, so that the
app and its tests also run there.

## Looking at it without a device

A debug build runs on Linux (X11 and any Vulkan driver, `mesa-vulkan-drivers` is enough):

```sh
GSTREAM_PROFILE=/tmp/p GSTREAM_DRIVE=/tmp/p.cmds GSTREAM_SIZE=393x852 cargo run -p gstream
```

`GSTREAM_DRIVE` takes scripted input, see `drive.rs`. The layout is the one of a phone of that size; video,
keyboard and the Android parts are not. Without KVM the emulator takes many minutes to boot and needs
`ANDROID_I_WANT_MY_TCG=yes`; `setprop ro.hw_timeout_multiplier 50` as root,
then `stop; start`, keeps Android from restarting itself over its own slowness. The `aosp_atd` images draw nothing that a screenshot would show.

## Parity

| Feature | Android | Note |
| --- | --- | --- |
| Home, library, search, details, Discover, Seerr, Trakt | yes | same code |
| Themes, settings, languages, Stupid Mode, pets | yes | the cats only in builds that have their pictures; F-Droid builds don't |
| Direct play, full screen, mini player | yes, seen on the emulator | real devices open |
| Tracks, subtitles, chapters, next episode, reporting | built, not tried | see "To try on real hardware" |
| Hardware decoding | MediaCodec, H.264 seen on the emulator's decoder | other formats and real chips open |
| Picture-in-picture | built, not tried | Android's own |
| App lock, hiding from screenshots | built, not tried | `FLAG_SECURE` |
| Books: EPUB, CBZ, CBR; PDF | built, not tried | PDF through `PdfRenderer` |
| Tor mode | built, not tried | Arti inside the app |
| HDR output | unknown | depends on device and mpv's `gpu` output |
| Music in the background, lock screen controls, headset buttons | **no** | playback pauses when the app leaves the screen; needs a `MediaSession` and a foreground service |
| Notifications | **no** | the app does nothing while not visible |
| Controllers | partly | only what Android turns into arrow and confirm keys |
| Screen reader (TalkBack) | **no** | eframe offers accessibility on Android only with GameActivity |
| AI upscaling, exclusive audio, taskbar, Discord status, own updates | no | Windows only |
| Local AI program | no | only the online or network assistant works |

## Known limits

- Text fields get the keyboard's text, but there is no cursor handling by the keyboard, no autofill and no
  paste button of the system. Passwords can be typed or pasted through the keyboard's clipboard.
- After coming back to a paused video the picture stays black until it goes on.
- A self-signed certificate works if it is installed as a CA on the device.
- The back gesture is delivered as a key (`enableOnBackInvokedCallback="false"`), so there is no preview of
  the predictive back gesture.

## Tested

2026-12-31, debug build for x86_64, Android 14 (API 34, AOSP image) in the emulator without KVM, drawing with
Vulkan (SwiftShader). **No real device yet, and no speed can be read from this.** The server was
`scripts/mock_server.py`, in front of the public Jellyfin demo.

| | Result |
| --- | --- |
| Start, start again, start after the activity was destroyed | works, nobody is signed out |
| Setup, sign-in, home, search, title page, settings, theme change | works |
| Scrolling by touch, back through pages, back from the first page leaves the app | works |
| Home button and return, also during a video | works, the video waits paused |
| Portrait and landscape; night mode, text size, density changed while running | works, same process |
| Soft keyboard: typing, deleting, dismissing, opening again | works |
| Copying to the system clipboard (diagnostic report) | works; pasting only through the keyboard |
| HTTPS with an unknown authority | refused (`unknown ca`) |
| HTTPS with an authority added to the device: sign-in and video | works |
| Video as the original file through MediaCodec, full screen, mini player | works |

Not tried: OpenGL ES drawing, everything marked so above, ARM64 (only built).

## To try on real hardware

1. Sign in, close the app, open it again: still signed in.
2. Keyboard: server address, user name, password with special characters and umlauts.
3. Back gesture from every page, and on Home (leaves the app).
4. Portrait, landscape, split screen, a tablet, a foldable.
5. Play H.264, HEVC 10-bit, AV1; check in playback info that `mediacodec` decodes and few frames drop.
6. Full screen, turning, mini player, picture-in-picture, home button and back to the app, screen off.
7. Audio tracks, text and picture subtitles, two subtitles, seeking, next episode, resume on another device.
8. Passthrough to a receiver, Bluetooth headphones, HDR display.
9. Server behind HTTPS with a public and with a self-installed certificate.
10. Tor mode: films and music through it.
11. Battery and memory over an hour of video (`adb shell dumpsys batterystats`, `dumpsys meminfo`).
