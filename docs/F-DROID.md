# F-Droid

Goal: the official F-Droid repository. **Not ready to be submitted yet**, see [Open](#open-before-submitting).
Sources, read 2027-01-01: [inclusion policy](https://f-droid.org/docs/Inclusion_Policy/),
[anti-features](https://f-droid.org/docs/Anti-Features/) with
[their definitions](https://gitlab.com/fdroid/fdroiddata/-/blob/master/config/antiFeatures.yml),
[reproducible builds](https://f-droid.org/docs/Reproducible_Builds/).

## Required by the policy

| Requirement | State |
| --- | --- |
| FOSS licence, public source | MIT, public on GitHub |
| All dependencies free | 568 crates in the graph for `aarch64-linux-android`, build ones included: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, Unlicense, CC0, 0BSD, BSL-1.0, MIT-0, MPL-2.0, CDLA-Permissive-2.0 (`webpki-roots`, a data licence). `self_cell` is Apache-2.0 or GPL-2.0: taken as Apache |
| No Java libraries, Google services, tracking or ads | `releaseRuntimeClasspath` is empty; `check-apk.py` looks for Google's and AndroidX classes in the APK |
| Free build tools | Rust (rustup from Debian), Android SDK and NDK, Gradle, Android Gradle plugin, meson, cargo-ndk |
| No prebuilt binaries in the APK | libmpv, FFmpeg and everything below from pinned commits (`scripts/build-mpv-android.sh`) |
| LGPL obligations | FFmpeg `--enable-version3` without `--enable-gpl` (mbedTLS is Apache 2.0, so LGPL 3); mpv `-Dgpl=false`; separate replaceable `.so` files |
| Licence texts in the APK | `assets/LICENSE`, `assets/THIRD_PARTY.md`, `assets/native-licenses/`, `assets/licenses/` (Rust crates and Inter). Three MIT crates ship no text anywhere (`cookie-factory`, `void`, and the build-time macro `derive-deftly-macros`): they are listed by name and licence only |
| No downloading of executables | the app has no updater on Android |
| Unique application id | `io.github.strongegurke.gstream` |
| Permissions | `INTERNET`, and for background music `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `WAKE_LOCK`; checked in the APK |
| No third party's rights | no fan art, see below |

## Pictures and other assets

The rules for anything that goes into the APK:

1. Its licence is free and allows passing it on, also by others and with changes.
2. It doesn't show another party's character, logo or trademark. Fan art isn't enough, whatever licence the
   artist gives: the character isn't theirs to license.
3. Author, licence and source are written down (`THIRD_PARTY.md`, for pets also `pet.json`), and the licence
   text goes into the APK where the licence asks for it.
4. What fails these stays out of the Android build in the code (`cfg(target_os = "android")`, `build.rs`), and
   `scripts/check-apk.py` fails an APK that holds it, also when it is compiled into a library. CI runs it.

| Asset | In the APK | Why |
| --- | --- | --- |
| Inter fonts | yes | OFL 1.1, text packed |
| Phosphor icons | yes | MIT (`egui-phosphor`) |
| GStream logo and icon | yes | the project's own, under its MIT licence. Not verified beyond what is in the repository |
| Poring | **no** | fan art (CC BY 4.0 by Gbzoid) of a character from Gravity's Ragnarok Online. The policy asks for apps that infringe no copyright or trademark |
| Pixel Cats | **no** | may be used in programs but not passed on as files; an APK is passed on as it is |

Windows builds are unchanged and keep both pets. On Android there is no built-in pet and none was drawn in its
place: loading pages show the spinner, the Pet page says that a pack can be added. The word "Poring" is still in
translation texts inside of the library; no picture of it is.

## Cinemeta

**What it is.** Stremio's public catalogue at `v3-cinemeta.strem.io`, a service that isn't free software. GStream
asks it for two things only:

| Request | When | Setting (Settings → Discovery) | Default on Android |
| --- | --- | --- | --- |
| `/catalog/{movie,series}/top.json`, lists of popular titles | Home and Discover, while there is no Seerr that answers | Popular titles without Seerr | **off** (Windows: on) |
| `/catalog/{movie,series}/top/search={term}.json`, search | while typing in the search | Search the public catalogue too | off everywhere |

Posters of titles found this way are loaded from the addresses the catalogue names. With both switches off,
GStream sends it nothing. Code: `crates/api/src/discover.rs`, `crates/app/src/discover.rs`, `beyond.rs`.

**The rule.** F-Droid's anti-feature `NonFreeNet` is for an app that "promotes or depends entirely on a
non-free network service".

**Decision.** The catalogue stays, because it is useful and optional, and starts switched off on Android, so
GStream neither depends on it nor contacts it unasked. Nothing is hidden: the switch, the Privacy page and the
store text name it. The recipe declares no anti-feature. A reviewer may still hold that offering it at all
promotes it; then `NonFreeNet` would be added to the metadata, which doesn't keep the app out.

The CI test reads the settings file after a fresh install and fails if either switch is on. A choice a user made
is kept across updates.

## Everything GStream connects to on Android

| Where | When |
| --- | --- |
| Your Jellyfin server | always; it is what the app is for |
| Seerr, beside your server | looked for and signed in to with your Jellyfin account, unless disconnected (`decisions/0017-seerr-by-itself.md`). Posters of its titles come from `image.tmdb.org`, which isn't a free service |
| Cinemeta | only after switching it on, see above |
| Tor network, `check.torproject.org` | only with Tor mode on |
| The assistant's model | only if switched on, at the address you enter (presets are local programs) |
| trakt.tv | the server's Trakt plugin talks to it; GStream only opens `trakt.tv/activate` in your browser when you ask |
| GitHub, Telegram, Signal, mail | only opened in another app when you press the button under "Report a problem" |

No request for updates on Android (`Updater::check` returns at once), no Discord, no telemetry.

## Build

`fdroid/io.github.strongegurke.gstream.yml` was built with `fdroid build` on 2027-01-01, as fdroiddata's CI does
it: image `registry.gitlab.com/fdroid/fdroidserver:buildserver` (Debian trixie), `fdroidserver` `08c94c9`,
`fetchsrclibs` then `build --on-server --refresh-scanner`, unprivileged user. The source scanner passed and the
build produced `app-release-unsigned.apk` for arm64-v8a, which passes `check-apk.py` and is aligned for 16 KiB
pages.

Differences from F-Droid's own servers, from where it was run:

- `Repo` and `commit` pointed at a local copy of the branch.
- The `freetype` srclib was read from its GitHub mirror, as `git://` was blocked here; the script checks the
  commit either way.
- A proxy certificate and Java proxy settings were added. Maven Central refused some requests as too many
  through that proxy; the run was repeated with the downloaded files kept.

The recipe takes the native sources from F-Droid's `srclibs`, all nine of which fdroiddata already has, so the
scanner sees every source. Also checked: `fdroid lint` (clean), `fdroid rewritemeta` (no changes),
`fdroid checkupdates` with a trial tag (it read the version from `android/version.properties`).

These runs were made before the mobile interface of 1.0 and before Android got its own version and the tag
pattern `android-v*`. The recipe hasn't been run with `fdroid` since; do that with the release commit.

The build of `0b9296d`, the last commit that changes code, succeeded too (SHA-256
`b052852bc025636f917c00713c78c437b42c69e2d601e524008c46e957315866`).

Only arm64-v8a is built for F-Droid: phones and tablets need nothing else. x86_64 is built and tested in this
project's CI for the emulator.

## Reproducibility

Recommended by F-Droid, not required.

**Measured:** two `fdroid build` runs of commit `89f6d1e`, in two containers made from the same image, each
compiling libmpv, everything below it and GStream from source, gave **byte-identical** APKs (SHA-256
`51847487b254f96614b285819b945541ab85fb389ff437e5d9df58d263523843`). The second was given the first one's
downloaded Maven artifacts.

**Limits of that:**

- Same image, same day, same folder. It doesn't show that a build next year, with newer Debian packages,
  comes out the same.
- **Not across folders.** `libmpv.so` keeps the folder it was built in (meson's configuration line, its config
  folder and a leftover library path). For F-Droid to publish an APK signed by this project, that APK has to be
  built in F-Droid's folder, `/home/vagrant/build/io.github.strongegurke.gstream`, for example in the same image.
  The APKs of this project's CI are built elsewhere and don't match.

Pinned: `Cargo.lock`, the native sources by commit, NDK, build tools, Android Gradle plugin, and in the recipe
Rust 1.100.1. Not pinned: meson, nasm, CMake and the JDK, which come from Debian at whatever version it has
then.

## Open before submitting

1. **A real device.** Nothing has run on one (`ANDROID.md`).
2. **Age of the project.** The policy wants six months of public development, unless the app has proven users,
   its author already has apps on F-Droid, or it serves an event. The first commit here is from late 2026.
3. **A tagged release that contains the Android app**; the recipe's `commit` names it.
4. **For the maintainer to decide:** whether to accept a `NonFreeNet` label if a reviewer asks for it; whether
   to aim for reproducible builds signed with an own key (`ANDROID.md#release-signing`); to confirm that the
   logo may stand under the MIT licence.
5. Likely reviewer questions: Arti from a git revision instead of crates.io (see `Cargo.toml`); the optional
   connections above.

The licence of GStream stays as it is. Compatibility was checked from the declared licences and build options,
not by a lawyer.

## Updates

F-Droid manages updates. The app never installs an APK and never asks GitHub for a version on Android.
