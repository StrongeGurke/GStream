# F-Droid

Goal: the official F-Droid repository. **GStream is not ready to be submitted yet.** This says why.

## Open before submitting

1. **A release that contains the Android app**, tagged, with the recipe pointing at its commit.
2. **The recipe** `fdroid/io.github.strongegurke.gstream.yml` has never run through `fdroid build`. Expect work
   on: the sources `build-mpv-android.sh` clones (F-Droid prefers them as `srclibs`; the script uses what
   already lies in `$MPV_WORK/src/<name>`), installing the Rust toolchain, and the Gradle step finding the
   libraries.
3. **Real devices**: playback has to work on hardware before it goes to users.
4. **Screenshots** of the Android app for `fastlane/metadata/android/en-US/images/phoneScreenshots/`,
   of content that may be shown.
5. **Reproducible builds** were not checked. Pinned: `Cargo.lock`, the mpv sources by commit, NDK,
   build tools, Gradle plugin. Not pinned: the Rust version (the recipe names one) and Gradle itself.

## What a reviewer will look at

| Topic | State |
| --- | --- |
| Licence | MIT. libmpv and FFmpeg as LGPL builds (`-Dgpl=false`, no `--enable-gpl`); `--enable-version3` for mbedTLS (Apache 2.0), so FFmpeg is LGPL 3 |
| Rust crates for Android | MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, Unlicense, CC0, MPL-2.0 (`option-ext`), CDLA-Permissive (`webpki-roots`) |
| Prebuilt binaries in the APK | none: libmpv and everything below it is built from source, pinned in the script |
| Google Play services, Firebase, tracking, ads, AndroidX | none |
| Permissions | only `INTERNET` |
| Keys in the code | only public ones (`assets/update.pub`, not used on Android) |
| Updates | F-Droid's. The app has no updater on Android and never asks GitHub |
| Fonts | Inter (OFL 1.1), Phosphor Icons (MIT) |
| **Cats** | their licence forbids passing the pictures on as files. They are not in the repository, so F-Droid builds have none |
| **Poring** | the art is CC BY 4.0, but it is fan art of a Ragnarok Online character. A reviewer may see a trademark or copyright problem. Decide before submitting; removing the pack is a small change |
| Arti from a git revision | allowed as source, but a reviewer may ask why it is not from crates.io (see `Cargo.toml`) |

## Anti-features to expect

- **NonFreeNet**: rows of popular titles come from Stremio's Cinemeta, on by default. Either declare it or
  switch it off by default on Android. This is a product decision that hasn't been made.
- The pet's assistant can use an online model, off by default and chosen by the user. Seerr, Trakt and Gelato
  are optional server software.

## Not decided

The licence of GStream stays as it is. Nothing here needs it changed.
