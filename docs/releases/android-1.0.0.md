# GStream for Android 1.0.0 – EARLY ACCESS

**This is an early-access pre-release, not a stable version.** It has been tested in emulators; testing on
real devices is only beginning. Expect bugs, and please report them.

The first release of GStream for Android: a client for your own Jellyfin server that plays files as they are.

## Download

| File | For |
| --- | --- |
| `GStream-android-1.0.0-arm64-v8a.apk` | Phones and tablets |
| `GStream-android-1.0.0-x86_64.apk` | Emulators and the few x86 devices |
| `SHA256SUMS-android.txt` | SHA-256 of the two files |

Requires **Android 8.0 (API 26) or newer**. Package `io.github.strongegurke.gstream`, version 1.0.0 (10000).

SHA-256:

```
c618f9e789908f3d63b7102d7610d79d3c98b788a0e15ce9075880ff5cc3f290 GStream-android-1.0.0-arm64-v8a.apk
ee934f613388eb9cf44cccda85887bfe06f5b24f7cb99e0d9dd1154ed7b549ea GStream-android-1.0.0-x86_64.apk
```

## Install

1. Download the `arm64-v8a` APK on your phone.
2. Open it. Android asks once to allow installing apps from your browser or file manager.
3. Start GStream and enter the address of your Jellyfin server.

To verify the download: `sha256sum -c SHA256SUMS-android.txt --ignore-missing` (Windows:
`Get-FileHash <file>`), and `apksigner verify --print-certs <file>`. The signing certificate's SHA-256
fingerprint is

```
cace9269d04dbb8d75f6a4df250cb930ac49f49698d4a329d59273fc416f08e7
```

Updates of GStream are signed with this key. Android refuses any other, so never uninstall the app just because
an "update" won't install. If you installed a test build from the project's CI or a developer build before,
that one has another key and has to be uninstalled first (this removes its settings and sign-in).

## Highlights

- Navigation at the bottom that grows into search, libraries and account
- Rows and pages that scroll the way your finger goes; the back gesture shows the page it leads to
- Direct play with MediaCodec or in software, subtitles and audio tracks, resume, next episode
- Music goes on in the background, with controls in the notification, on the lock screen and on headsets
- Books, comics, photos; AMOLED, Nekora and Biscuit themes

## Known limitations

- Early access: Bluetooth, audio focus, battery, heat and 120 Hz behaviour are not yet verified on real devices
- A very fast flick right after another may now and then not move the page (seen in the emulator)
- Android picture-in-picture over other apps is missing
- HDR output is not implemented (HDR films are tone mapped)
- No screen reader support; no paste from the system clipboard into fields
- The app does not update itself: install a newer APK over it
- No built-in pet on Android; popular titles from Stremio's Cinemeta (not free software) are off until you switch
  them on

Not on Google Play or F-Droid. [Privacy](https://github.com/StrongeGurke/GStream/blob/android-v1.0.0/docs/PRIVACY.md):
no tracking; the permissions are internet access and what background music needs. GStream is MIT licensed; the
licences of everything inside, libmpv and FFmpeg as LGPL among them, are in the APK under `assets/`.
