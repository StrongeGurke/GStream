# GStream for Android 1.0.0

The first release of GStream for Android: a client for your own Jellyfin server that plays files as they are.

**Download:** `GStream-android-1.0.0-arm64-v8a.apk` for phones and tablets (Android 8 or newer).
`…-x86_64.apk` is for emulators and the few x86 devices. Compare the file with `SHA256SUMS-android.txt`.

## Highlights

- Navigation at the bottom that grows into search, libraries and account
- Search whose field rides on the keyboard
- Rows and pages that scroll the way your finger goes
- Music and a small film in a bar above the navigation
- Direct play with MediaCodec or in software, subtitles and audio tracks, resume, next episode
- Books, comics, photos; AMOLED, Nekora and Biscuit

## Not there yet

- Music in the background, lock screen controls, headset buttons
- Android picture-in-picture over other apps
- HDR output (HDR films are tone mapped)
- Screen reader support

## Good to know

- Popular titles from Stremio's Cinemeta, a service that isn't free software, are off until you switch them on.
- No built-in pet on Android (see `docs/F-DROID.md`).
- [Privacy](../PRIVACY.md): no tracking, only the internet permission.
- This APK is signed with the project's Android key. An APK from F-Droid, once there is one, is signed with
  another key and can't replace it without uninstalling first.
