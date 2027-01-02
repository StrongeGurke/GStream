# GStream on Android

The same app as on Windows, from the same code, with an interface of its own for the hand
(`ANDROID-UX.md`). Why it is built this way: `ANDROID-TECHNICAL-RESEARCH.md` and
`decisions/0018-android.md`. State of F-Droid: `F-DROID.md`. What the app sends and keeps: `PRIVACY.md`.

**Nothing has run on a real device yet.** Everything below that says "emulator" was seen on an x86_64 emulator.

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
./scripts/build-android.sh release arm64-v8a      # unsigned, unless a key is named, see below
python3 scripts/check-apk.py android/app/build/outputs/apk/release/app-release-unsigned.apk arm64-v8a
```

### On Windows

The same scripts run in Git Bash, except for libmpv, which runs in an [MSYS2](https://www.msys2.org) UCRT64
shell (once): `pacman -S make git diffutils mingw-w64-ucrt-x86_64-{gcc,meson,ninja,nasm,cmake,python,python-jinja,pkgconf}`,
then `ANDROID_HOME=C:/Android/Sdk ./scripts/build-mpv-android.sh x86_64 arm64-v8a`. Keep the sources on the
same drive as the checkout. `scripts/build-android.sh` wants `python3` on the PATH.

An emulator like the phone most tried: API 36 Google APIs x86_64, 1080×2340, 450 dpi (`android-smoke.py` was
written for 440), GPU `host`. Hardware acceleration is the Windows Hypervisor Platform
(`emulator -accel-check`).

To run the emulator test there: `adb shell wm density 440`, three-button navigation
(`adb shell cmd overlay enable com.android.internal.systemui.navbar.threebutton`; gesture navigation takes the
test's swipes for Home and Back), `python scripts/test_server.py --art`, then
`python scripts/android-smoke.py OUT APK`.

- **NDK:** only 28.2.13676358 is accepted (`scripts/android-ndk.sh`). A shell or CI runner that names
  another one in `ANDROID_NDK_HOME` would otherwise build with it without saying so, which GitHub's runners did
  until this was pinned.
- **ABIs:** `arm64-v8a` is what phones need. `x86_64` is built for the emulator.
- **Version:** Android has its own, in `android/version.properties`; Gradle, the app and F-Droid read it
  there. The version code is `major * 10000 + minor * 100 + patch`, and Gradle and a test fail when the two
  don't fit. Windows keeps the version of `Cargo.toml`.

Minimum: Android 8.0 (API 26). Target: API 36. 16 KiB page sizes are supported.

## Release signing

Releases are early access so far and are signed on the maintainer's PC with the one permanent key. The public
fingerprint of its certificate is in [`android/signing-certificate.sha256`](../android/signing-certificate.sha256).
A debug or CI test APK has another key: Android refuses to install a release over it, or it over a release.

Gradle signs a release when these four environment variables are set. A part of them, or a key inside of the
repository, stops the build; without them the APK is unsigned.

| Variable | What |
| --- | --- |
| `GSTREAM_KEYSTORE` | Path of the keystore file, outside of the repository |
| `GSTREAM_KEYSTORE_PASSWORD` | Its password |
| `GSTREAM_KEY_ALIAS` | Name of the key in it (`gstream`) |
| `GSTREAM_KEY_PASSWORD` | Password of the key (with PKCS12 the same as the keystore's) |

`scripts/release-android.sh` sets them for one run. It asks for the password without echo (so it is in no
command line, history or log), builds both ABIs, checks them and writes `dist/android/` with
`SHA256SUMS-android.txt`. It stops when an APK isn't signed by the noted certificate.

```sh
export GSTREAM_KEYSTORE=/c/Android/signing/gstream-release.p12   # wherever it is kept, never in the repository
./scripts/release-android.sh                                    # --new-key once, before the first release
```

The key is PKCS12, RSA 4096, valid for 10000 days, with `CN=GStream` only.

### Keeping the key

- **Losing the key or its password means no more updates.** Every user would have to uninstall, and loses the
  settings and the sign-in. There is no way to recover or replace it.
- Put the keystore file **and** its password into a password manager, and keep a second copy of the file
  offline (a USB stick that is not in the PC). Check once that the copy opens:
  `keytool -list -keystore <copy>`.
- Whoever has the file and the password can publish an update that installed copies accept. Never commit it
  (`.gitignore` refuses `*.jks`, `*.keystore`, `*.p12`), send it or put it into a ticket or chat. Keep the folder
  readable by your own account only.
- `assets/update.pub` and its private half belong to the Windows updater and have nothing to do with it.
- F-Droid signs its own builds with its own key. An APK from GitHub and one from F-Droid can't replace each
  other, unless the build is made reproducible and F-Droid publishes yours (see `F-DROID.md`).

### Signing on GitHub

Not in use: the job `sign` in `.github/workflows/android.yml` only runs when the workflow is started by hand with **sign**
ticked (possible once the workflow is on the default branch). It runs nothing of the repository, signs the APK
that passed the emulator test and keeps it as an artifact of the run. It publishes nothing.

1. **Settings → Environments → `release`**, set up as in `RELEASING.md`. Its deployment rule there allows only
   tags `v*`; to sign from a branch, that rule would have to name the branch too.
2. Add the environment secrets `ANDROID_KEYSTORE_BASE64` (`base64 -w0 gstream-release.jks`),
   `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`.

Neither way has been run with a key, as there is none. Checked without one, with Gradle's `signingReport`:
unsigned without the variables, an error naming the missing ones for a partial set, the key taken over when all
four are set, no password in the output, and a key inside of the repository refused.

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
| Built-in pets | the cats (not in forks) and Poring | none, see [F-DROID.md](F-DROID.md); packs can be added |
| Popular titles from Cinemeta | on | off until switched on |
| Stand-ins | | `crates/app/src/portable/`, `player/host_gl.rs` |

`droid.rs` is what the shared code asks of Android. On Linux it answers with made-up values.

## Looking at it without a device

- **Linux preview** (same renderer and video path as Android): needs X11, and for video mpv 0.38 or newer
  (distributions often ship an older one, which can't load files).
  `GSTREAM_PROFILE=/tmp/p GSTREAM_DRIVE=/tmp/p.cmds GSTREAM_SIZE=393x852 cargo run -p gstream`
- **Emulator**: `.github/workflows/android.yml` builds both ABIs, checks the APK (`scripts/check-apk.py`) and
  runs `scripts/android-smoke.py` in an emulator with KVM (Android 15, x86_64, Pixel 5 size) against a real
  Jellyfin 12.4 server. Screenshots, the Android log and the memory figures are artifacts of the run.
- Without KVM the emulator takes many minutes and shows "isn't responding" dialogs of the system itself.
  Its Vulkan (SwiftShader) crashed the emulator with wgpu, which is one reason glow is used.

## What works, what doesn't

- **CI**: asserted by the emulator test on every run.
- **By hand**: seen once by hand in an emulator while the port was written; no test asserts it.
- **Untried**: built, never run on Android.

| Feature | State |
| --- | --- |
| First start, setup, sign-in (ASCII) | CI |
| Rows and pages: up and down, sideways, diagonal, fast; no taps by scrolling | CI, and headless tests of the gestures |
| Dock and its sheets, switching quickly | CI |
| Search: keyboard opens, back closes it first, a tap brings it again | CI |
| Detail page, small phone, tablet, landscape | CI (screenshots) |
| Small player on the dock: a sheet over it, opening it again, stopping | CI |
| Update over an installation keeps the sign-in; uninstalling leaves nothing | CI (same version installed again) |
| Direct play, pause, seek while paused, audio track, subtitles | CI |
| Playback report to the server (direct play, position, pause) | CI |
| Rotation during playback; leaving to the launcher and coming back | CI |
| Back from the player to the small player | CI |
| Remote control from the server (play, pause, seek, tracks, stop) | CI |
| Cinemeta off on a fresh install | CI |
| Access token kept over a restart; settings, themes, languages | by hand |
| Accented letters from the soft keyboard | by hand (the prototype lost them, the app's `InputConnection` does not) |
| Full screen button | by hand |
| Books (PDF through `PdfRenderer`, EPUB, CBZ/CBR), photo viewer, file picker, adding a pet pack | untried |
| Tor mode, app lock, Seerr, Trakt, SyncPlay | same code as Windows, untried |
| Server behind HTTPS (public or own certificate) | untried: the test server speaks HTTP |
| **Anything on a real device** | **untried** |
| Music in the background with its notification, lock screen and headset buttons; audio focus; pause on unplugging | built (`NowPlaying.java`, `MediaService.java`); films pause on leaving the screen |
| Back gesture showing the page it leads to (Android 14 on; 13 without the picture, older as before) | built |
| Android picture-in-picture | missing; the button shows the in-app small player |
| Notifications, controllers beyond arrow keys, screen reader | missing (accessibility in eframe needs `GameActivity`) |
| Paste from the system clipboard into a field | missing (the keyboard's clipboard works); copying works |
| Discord, taskbar, AI upscaling, exclusive audio, HDR output, smooth motion, own updates | Windows only, hidden |

Without a built-in pet, the menu of the pet (shortcuts, status, the assistant) is only there after a pack was
added under Settings → Pet.

## Video and audio

The emulator has no phone's video hardware. Its MediaCodec decoders and Android's software decoders say nothing
about what a phone can do, its battery or its picture.

| Video (1280×720, test pattern) | In the emulator (CI) | Real device |
| --- | --- | --- |
| H.264 8 bit | direct play, **MediaCodec** | untried |
| VP9 8 bit | direct play, **MediaCodec** | untried |
| H.264 10 bit | direct play, software | untried |
| HEVC 10 bit | direct play, software | untried |
| HEVC "HDR10" | direct play, software, tone mapped by mpv. The file is an SDR pattern tagged as PQ: it says nothing about colours | untried |
| AV1 10 bit | direct play, software (dav1d) | untried |
| MPEG-2 | direct play, software | untried |
| 4K, high frame rates, XviD, WMV, ProRes | untried (FFmpeg has software decoders) | untried |

| Audio and subtitles | State |
| --- | --- |
| AAC, FLAC, AC3, EAC3, TrueHD, Opus, Vorbis, MP2 | played without an error in CI; **nothing was listened to** (the emulator has no audio) |
| DTS | built in, untried |
| Passthrough to a receiver | implemented by mpv's AudioTrack output, untried |
| Bluetooth, sound quality, volume keys | untried |
| Switching the audio track | CI |
| SRT and ASS text subtitles | CI: SRT switched on, in the picture and of fitting size; ASS seen in a screenshot |
| Picture subtitles (PGS), external files, two at once | untried |

**HDR output is not implemented:** the video passes through an SDR picture of the interface, and mpv tone maps.

Decoding order with "Automatic": `mediacodec` (zero copy), `mediacodec-copy`, software. The Android log says
which one plays: `adb logcat -s GStream | grep decoder`.

Resources: a player and its video output are freed when playback stops; one framebuffer of the last picture's
size is kept until the app ends. Memory in the emulator (PSS, commit `a549f3e`, library with covers): 55 MB on
Home before anything was played, 66 MB after scrolling it, 95 MB after eight videos with nothing playing. One
run can't tell what of that is a cache that stops growing; memory over hours of use has not been measured on a
device. The CI artifacts have it in `meminfo.txt`, and frame times in `perf.txt`. The emulator renders in
software, so its frame times say nothing about a phone.

## Known limits

- egui judges the speed of a swipe from the last 100 ms. While frames take longer than about 50 ms, a flick
  moves the page but doesn't roll on.
- In the background nothing is drawn. While music plays the app is still looked after twice a second, so that
  the queue goes on and the server hears of it (`android.rs`, `Host`); a film is paused by `onStop`.
- The notification has no seek bar before Android 13.
- On phones in landscape the camera cutout stays black beside the video.
- A self-signed server certificate works if it is installed as a CA on the device (untried).

## Findings from the emulator

- **Clipped status bar in portrait screenshots:** the emulator's, not GStream's. The launcher shows the same
  before GStream has ever run (`00-launcher.png`), and SystemUI's status bar window is 66 px high there although
  the camera cutout needs 136 (`window.txt`). It heals after the first rotation. GStream gets 136 px as inset
  from its first frame and stays below it. A real phone should still be looked at.
- **Fixed, huge subtitles upright:** SRT lines were drawn at the bottom of the screen, far below the picture
  and several times too large. mpv sizes and places text subtitles by the window unless told not to; Android
  now keeps them in the picture (`sub-use-margins=no`, `sub-scale-with-window=no`). ASS was not affected.
- **Open:** in one earlier CI run (commit `3eb4d91`) the screenshot ten seconds after coming back showed the
  detail page instead of the paused player; the next Back press showed the mini player at the right position.
  The test did not look at the picture then. It does now, and the paused picture was there in each of the three
  runs since. The cause was not found; item 9 of the list below covers it.

## Checklist for a real device

Nothing of this has been done. Note the phone, its Android version and the result. Useful:

```sh
adb install -r gstream.apk
adb logcat -s GStream                                          # what the app says, decoder included
adb shell dumpsys meminfo io.github.strongegurke.gstream       # memory
```

A release APK is unsigned; for testing use the `debug` build, or the test APK of a CI run (signed with a
throwaway key, so it can't update an APK signed with another one).

**Install and sign in**
1. [ ] Install. First start shows the setup in the phone's language. Close from recent apps, start again.
2. [ ] Sign in to your server. Force stop (Settings → Apps), start: still signed in. Restart the phone: still
   signed in.
3. [ ] A password with umlauts, `ß`, `€` and an emoji, typed on the keyboard. Long press for accents. Try a
   second keyboard app. Backspace and Enter work.

**Gestures and the dock**
- [ ] Home: swipe up and down over covers, sideways over covers, diagonally, fast; at the start and end of a
  row. Nothing opens by scrolling; a finger that stops a rolling list opens nothing.
- [ ] A quick flick keeps rolling after the finger has left, like in other apps, also while covers load.
  (The emulator is too slow to show this; only tests without a screen have checked it.)
- [ ] A swipe from the screen's edge for Back, in the middle of scrolling: the next swipe behaves.
- [ ] Dock: every place, the sheets, quickly one after another. Every entry reached with the thumb.
- [ ] Search: the field stays on the keyboard while it moves; Back closes the keyboard, then the search.
- [ ] Music and a small film: the bar above the dock, open, pause, stop.

**Music out of sight**
- [ ] Play an album, go home and lock the screen: it plays on, the next song starts, the server shows what plays.
- [ ] Notification, lock screen, headset buttons, Bluetooth: play, pause, next, previous, seek; cover and title.
- [ ] A call, another player, unplugging the headphones: pause, and go on where that is expected.
- [ ] Swipe the app from the recent apps: the music stops, no notification stays. Battery over an hour.

**Gesture back and covers**
- [ ] A slow swipe from either edge: the page follows, the one below shows; letting go early brings it back.
- [ ] Tap a cover: it stays the same picture all the way, with no jump at the end, and back again.
- [ ] Setup and sign-in: switch between the fields many times; the keyboard stays.

**Layout and navigation**
4. [ ] Status bar and navigation bar (gestures and three buttons) cover nothing, upright and turned, on Home,
   search, details, settings and in the player. Also right after the start, before turning once.
5. [ ] Back gesture from every page and dialog; on Home it leaves the app. Turn the phone on each.
6. [ ] Search, detail page, settings, themes AMOLED, Nekora, Biscuit; another language.
7. [ ] Settings → Pet: says there is none; add a `.gspet` pack, use it, remove it.

**Playback**
8. [ ] Direct play with picture **and sound** (the server's dashboard says "Direct play").
9. [ ] Pause, go home, come back after 10 seconds and after 10 minutes: the paused picture is there, Play goes on.
10. [ ] Seek while playing and while paused; the picture follows and stays.
11. [ ] Switch audio track and subtitles (SRT, ASS, PGS); two subtitles; next episode.
12. [ ] Small player, full screen, back and forth; turn the phone in each; screen off and on.
13. [ ] H.264, HEVC 10 bit, AV1, VP9: note `decoder:` in the log, dropped frames (playback info), heat and
    battery over an hour.
14. [ ] An HDR film: colours plausible (tone mapped, not grey or oversaturated).
15. [ ] Headphones, Bluetooth, unplug while playing.

**Network**
16. [ ] Switch from Wi-Fi to mobile data and back while browsing and while playing.
17. [ ] Flight mode for a minute while playing, then off: playback goes on or says what is wrong.
18. [ ] Server off or wrong address: a clear message, no hang; it recovers when the server is back.
19. [ ] HTTPS with a public certificate, and with an own CA installed on the phone.

**Long use**
20. [ ] An hour of browsing and several films: no slowdown, memory from `dumpsys meminfo` does not keep growing.
21. [ ] Tablet, foldable, split screen, if at hand.
