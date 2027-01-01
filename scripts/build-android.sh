#!/usr/bin/env bash
# Builds the APK of GStream for Android: cargo-ndk for the Rust library, Gradle for the package.
#
#   scripts/build-android.sh [debug|release|native] [arm64-v8a] [x86_64]
#
# `native` builds the release library of Rust and stops before Gradle, for F-Droid, which runs
# Gradle itself.
#
# Needs the Android SDK and NDK (ANDROID_HOME), cargo-ndk 4, Gradle 8.14 and libmpv from
# scripts/build-mpv-android.sh. A release APK is unsigned unless the GSTREAM_KEYSTORE variables
# name a key, see docs/ANDROID.md.
set -euo pipefail

cd "$(dirname "$0")/.."
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
. scripts/android-ndk.sh

kind=${1:-debug}
[ $# -gt 0 ] && shift
[ $# -gt 0 ] || set -- arm64-v8a
case $kind in
    # Without debug info: it would make the library many times larger.
    debug) profile=() task=assembleDebug; export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=true ;;
    release) profile=(--release) task=assembleRelease ;;
    native) profile=(--release) task= ;;
    *) echo "debug, release or native, not $kind" >&2; exit 1 ;;
esac

targets=()
for abi in "$@"; do
    [ -f "vendor/android/$abi/libmpv.so" ] || {
        echo "vendor/android/$abi/libmpv.so is missing: scripts/build-mpv-android.sh $abi" >&2
        exit 1
    }
    targets+=(-t "$abi")
done

# Only what this build is asked for goes into the APK.
rm -rf android/app/src/main/jniLibs
# 16 KiB pages, as Android 15 devices may have them.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
# Keeps the paths of this machine out of the library, as reproducible builds need: in the Rust
# code, and in the C code that some crates bring along.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$PWD=/gstream --remap-path-prefix=$cargo_home=/cargo"
map="-ffile-prefix-map=$PWD=/gstream -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$ANDROID_NDK_HOME=/ndk"
export CFLAGS="${CFLAGS:-} $map" CXXFLAGS="${CXXFLAGS:-} $map"
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}
cargo ndk "${targets[@]}" -P 26 -o android/app/src/main/jniLibs \
    rustc -p gstream --lib --crate-type cdylib --locked "${profile[@]}"

# The notices of the Rust libraries and of the font go into the APK, beside those of libmpv.
notices=vendor/android/licenses/licenses
mkdir -p "$notices"
python3 scripts/licenses.py "$notices/rust-crates.txt" aarch64-linux-android
cp assets/fonts/OFL.txt "$notices/inter-ofl.txt"

[ -n "$task" ] || exit 0
# APKs hold the ABIs that were built, not all that lie in vendor/.
filters=$(IFS=,; echo "$*")
gradle --no-daemon -p android ":app:$task" -Pabis="$filters"
ls -l android/app/build/outputs/apk/"$kind"/*.apk
